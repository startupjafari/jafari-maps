import { IconButton } from '@jafari/maps-ui';
import { Bell, type LucideIcon, ListChecks, Maximize, Minimize, Radio, Siren, Truck, X } from 'lucide-react';
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { Bounds } from '@jafari/maps';
import { useLang, useT } from '../../i18n';
import { useFormat } from '../../lib/format';
import { relative } from '../../lib/freshness';
import { usePhone } from '../../lib/media';
import { useSession } from '../../lib/session';
import { cameraStore, setCovered, viewBounds } from '../../map/controller';
import { Sheet } from '../Sheet';
import { Alerts } from './Alerts';
import { Devices } from './Devices';
import { EventDetail } from './EventDetail';
import { Arrived, Feed } from './Feed';
import { useMarks } from '../layers/marks';
import { addPage, arrived, follow, getAlerts, getEventMarks, getFeed, getSummary, type Feed as FeedData, type Happening, LEVELS, MOST, type Pages, type Summary, totals } from './model';
import { EventsOnMap } from './OnMap';
import { SignIn } from './parts';
import { Rules } from './Rules';
import { Sources } from './Sources';
import { openTab, PERIODS, type Poll, serverNow, type Tab, tellTime, useCommand, usePoll, useServerNow, useWords } from './store';
import './command.css';

const PAGE = 100;
const DAY = 86_400_000;

/** Command Center, docs/P2_IMMERSIVE.md 6.5: what is happening, over the whole window. On a phone it is a sheet like the others. */
export default function CommandCenter({ onClose }: { onClose(): void }) {
  // What one person sees is not left for the next.
  const user = useSession((s) => s.user?.id ?? '');
  return <Center key={user} onClose={onClose} />;
}

function Center({ onClose }: { onClose(): void }) {
  const w = useWords();
  const phone = usePhone();
  const roomy = useWidth(1240);
  const user = useSession((s) => s.user);
  const { tab, filter, event } = useCommand((s) => s);
  const view = useView(filter.where === 'view');
  const ask = () => ({ bbox: view, since: serverNow() - PERIODS[filter.period] });
  const place = `${filter.period} ${filter.where} ${view?.join() ?? ''}`;
  const waiting = filter.where === 'view' && !view;
  const chosen = `${filter.level} ${filter.kinds.join()}`;
  const key = waiting ? null : `${place} ${chosen}`;
  const wanted = () => ({ ...ask(), kinds: filter.kinds, level: filter.level });

  const feed = usePoll(key, async (s) => told(await getFeed(wanted(), PAGE, s)));
  const pages = usePages(key, feed, (after, s) => getFeed(wanted(), PAGE, s, after));
  const window = useMarks((s) => s.view);
  const marks = usePoll(window ? `${filter.period} ${chosen} ${window.zoom} ${window.bbox.map((v) => v.toFixed(2)).join()}` : null, (s) => getEventMarks({ ...wanted(), bbox: window!.bbox }, window!.zoom, s));
  const summary = usePoll(waiting ? null : place, async (s) => told(await getSummary(ask(), s)));
  const alerts = usePoll(user ? 'open alerts' : null, (s) => getAlerts('open', 1, s));
  const { fresh, news, seen } = useNews();
  const sources = summary.data?.sources ?? [];

  const tabs: { id: Tab; icon: LucideIcon; label: string; count?: number }[] = [
    { id: 'feed', icon: Siren, label: w.tabs.feed },
    { id: 'alerts', icon: Bell, label: w.tabs.alerts, count: alerts.data?.open },
    { id: 'rules', icon: ListChecks, label: w.tabs.rules },
    { id: 'sources', icon: Radio, label: w.tabs.sources },
    { id: 'devices', icon: Truck, label: w.tabs.devices },
  ];
  const body = (id: Tab): ReactNode => {
    if (id === 'feed') return event ? <EventDetail key={event.id} event={event} sources={sources} back /> : <Feed feed={feed} pages={pages} summary={summary} fresh={fresh} />;
    if (id === 'sources') return <Sources summary={summary} />;
    if (id === 'devices') return <Devices />;
    if (!user) return <SignIn text={w.signInText[id]} />;
    return id === 'alerts' ? <Alerts sources={sources} onChange={alerts.reload} /> : <Rules />;
  };
  const switcher = (list: typeof tabs, on: Tab) => (
    <nav className="command__tabs" aria-label={w.sections}>
      {list.map((x) => (
        <button key={x.id} type="button" aria-current={x.id === on ? 'page' : undefined} onClick={() => openTab(x.id)}>
          <x.icon size={20} aria-hidden />
          <span>{x.label}</span>
          {!!x.count && (
            <>
              <span className="command__badge jm-num" aria-hidden>
                {x.count > 99 ? '99+' : x.count}
              </span>
              <span className="jm-sr">{w.alerts.count(x.count)}</span>
            </>
          )}
        </button>
      ))}
    </nav>
  );
  // The devices stand alone on the map: a hundred earthquakes over them would hide them.
  const map = <EventsOnMap marks={marks.data ?? null} sources={sources} quiet={tab === 'devices'} />;
  const news_ = <Arrived events={news} sources={sources} onClose={seen} />;

  if (phone)
    return (
      <>
        {map}
        <Sheet id={`command-${tab}`} title={w.title} heading={<Checked summary={summary} />} mapFirst={event ?? undefined} onClose={onClose}>
          {news_}
          {switcher(tabs, tab)}
          {body(tab)}
        </Sheet>
      </>
    );
  const right = tab === 'feed' ? 'alerts' : tab;
  return (
    <section className="command" aria-label={w.title}>
      {map}
      <Bar summary={summary} onClose={onClose} />
      <div className="command__news">{news_}</div>
      {roomy ? (
        <>
          <Island side="left" label={w.tabs.feed} scroll={event?.id ?? ''}>
            {body('feed')}
          </Island>
          <Island side="right" label={w.sections} head={switcher(tabs.slice(1), right)} scroll={right}>
            {body(right)}
          </Island>
        </>
      ) : (
        <Island side="left" label={w.sections} head={switcher(tabs, tab)} scroll={`${tab} ${event?.id ?? ''}`}>
          {body(tab)}
        </Island>
      )}
    </section>
  );
}

const told = <T extends { now: number }>(v: T): T => (tellTime(v.now), v);

export interface Paged extends Pages {
  /** The next page is on its way. */
  loading: boolean;
  /** It did not come. */
  failed: boolean;
  more(): void;
}
/** The first page is polled, older ones are read when they are asked for. */
function usePages(key: string | null, feed: Poll<FeedData>, get: (after: string, signal: AbortSignal) => Promise<FeedData>): Paged {
  const [state, setState] = useState<{ key: string | null; pages: Pages }>({ key: null, pages: { events: [], next: null } });
  const [loading, setLoading] = useState<'no' | 'yes' | 'failed'>('no');
  const running = useRef<AbortController | null>(null);
  useEffect(() => {
    if (feed.data && !feed.old) setState((s) => ({ key, pages: follow(s.key === key ? s.pages : null, feed.data!) }));
  }, [key, feed.data, feed.old]);
  useEffect(() => {
    setLoading('no');
    return () => running.current?.abort();
  }, [key]);
  const { next } = state.pages;
  const more = () => {
    if (!next || loading === 'yes' || state.key !== key) return;
    const ctl = (running.current = new AbortController());
    setLoading('yes');
    get(next, ctl.signal).then(
      (page) => {
        if (ctl.signal.aborted) return;
        setState((s) => (s.pages.next === next ? { ...s, pages: addPage(s.pages, page) } : s));
        setLoading('no');
      },
      () => ctl.signal.aborted || setLoading('failed'),
    );
  };
  return { ...state.pages, loading: loading === 'yes', failed: loading === 'failed', more };
}

/** Everything critical that comes while the mode is open, whatever is chosen in the feed. */
function useNews() {
  const known = useRef<Set<string> | null>(null);
  const from = useRef(-Infinity);
  const [fresh, setFresh] = useState<ReadonlySet<string>>(new Set());
  const [news, setNews] = useState<readonly Happening[]>([]);
  const poll = usePoll('critical', (s) => getFeed({ bbox: null, since: serverNow() - DAY, level: 'critical' }, MOST, s));
  const events = poll.data?.events;
  useEffect(() => {
    if (!events) return;
    // More than one answer holds: the rest has been there before, but was not seen.
    if (!known.current && poll.data!.next) from.current = events.at(-1)?.at ?? -Infinity;
    const come = arrived(known.current, events, from.current);
    known.current = new Set([...(known.current ?? []), ...events.map((e) => e.id)]);
    if (!come.length) return;
    setNews((n) => [...come, ...n]);
    setFresh((s) => new Set([...s, ...come.map((e) => e.id)]));
  }, [events]);
  return { fresh, news, seen: () => setNews([]) };
}

/** The visible part of the map, once it has come to rest. */
function useView(on: boolean): Bounds | null {
  const [box, setBox] = useState<Bounds | null>(null);
  useEffect(() => {
    if (!on) return;
    let timer: ReturnType<typeof setTimeout>;
    const look = () => setBox((b) => {
      const next = viewBounds()?.map((v) => +v.toFixed(2)) as Bounds | undefined;
      return next && next.join() !== b?.join() ? next : b;
    });
    look();
    const stop = cameraStore.subscribe(() => {
      clearTimeout(timer);
      timer = setTimeout(look, 500);
    });
    return () => {
      clearTimeout(timer);
      stop();
    };
  }, [on]);
  return on ? box : null;
}

function useWidth(min: number) {
  const [fits, setFits] = useState(() => innerWidth >= min);
  useEffect(() => {
    const query = matchMedia(`(min-width: ${min}px)`);
    const look = () => setFits(query.matches);
    look();
    query.addEventListener('change', look);
    return () => query.removeEventListener('change', look);
  }, [min]);
  return fits;
}

function Checked({ summary }: { summary: Poll<Summary> }) {
  const w = useWords();
  const t = useT();
  const lang = useLang();
  const now = useServerNow();
  return summary.data ? <p className="muted small">{w.updated(relative(summary.at, t, lang, now))}</p> : null;
}

function Bar({ summary, onClose }: { summary: Poll<Summary>; onClose(): void }) {
  const w = useWords();
  const t = useT();
  const f = useFormat();
  const title = useRef<HTMLHeadingElement>(null);
  const [full, setFull] = useState(!!document.fullscreenElement);
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
    const look = () => setFull(!!document.fullscreenElement);
    document.addEventListener('fullscreenchange', look);
    return () => document.removeEventListener('fullscreenchange', look);
  }, []);
  // The window goes back with the mode that has taken it.
  const mine = useRef(false);
  useEffect(() => () => void (mine.current && document.fullscreenElement && document.exitFullscreen().catch(() => {})), []);
  const all = summary.data?.sources.some((s) => s.loaded) ? totals(summary.data) : null;
  return (
    <header className="command__bar">
      <h2 ref={title} tabIndex={-1}>
        {w.title}
      </h2>
      {all && (
        <ul className="command__totals" aria-label={w.table}>
          {[...LEVELS].reverse().map((l) => (
            <li key={l} data-level={l}>
              <strong className="jm-num">{f.number(all[l])}</strong> {w.levels[l]}
            </li>
          ))}
        </ul>
      )}
      <Checked summary={summary} />
      {document.fullscreenEnabled && (
        <IconButton
          label={full ? w.unfull : w.full}
          icon={full ? Minimize : Maximize}
          onClick={() => {
            if (full) return void document.exitFullscreen().catch(() => {});
            mine.current = true;
            void document.documentElement.requestFullscreen().catch(() => (mine.current = false));
          }}
        />
      )}
      <IconButton label={t.app.close} hint="Esc" icon={X} onClick={onClose} />
    </header>
  );
}

function Island({ side, label, head, scroll, children }: { side: 'left' | 'right'; label: string; head?: ReactNode; scroll: string; children: ReactNode }) {
  const ref = useRef<HTMLElement>(null);
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => void body.current?.scrollTo(0, 0), [scroll]);
  // What the map shows next goes between the islands.
  useLayoutEffect(() => {
    const el = ref.current?.parentElement;
    if (!el) return;
    const measure = () => {
      const [l, r] = [el.querySelector('.command__island[data-side=left]'), el.querySelector('.command__island[data-side=right]')];
      setCovered({ left: l?.getBoundingClientRect().right ?? 0, right: r ? innerWidth - r.getBoundingClientRect().left : 0 });
    };
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    measure();
    return () => {
      watch.disconnect();
      setCovered({});
    };
  }, []);
  return (
    <section ref={ref} className="command__island" data-side={side} aria-label={label}>
      {head}
      <div ref={body} className="command__body">
        {children}
      </div>
    </section>
  );
}
