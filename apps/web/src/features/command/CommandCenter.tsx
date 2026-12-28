import { IconButton } from '@jafari/maps-ui';
import { Bell, type LucideIcon, ListChecks, Maximize, Minimize, Radio, ScrollText, Siren, Truck } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import type { Bounds } from '@jafari/maps';
import { useLang, useT } from '../../i18n';
import { channelsDict } from '../../i18n/channels';
import { riskDict } from '../../i18n/nano-risk';
import { relative } from '../../lib/freshness';
import { useNav } from '../../lib/nav';
import { useSession } from '../../lib/session';
import { cameraStore, viewBounds } from '../../map/controller';
import { closePanel } from '../close';
import { Sheet } from '../Sheet';
import { Alerts } from './Alerts';
import { Devices } from './Devices';
import { EventDetail } from './EventDetail';
import { Feed } from './Feed';
import { useMarks } from '../layers/marks';
import { addPage, arrived, follow, getAlerts, getEventMarks, getFeed, getSummary, type Feed as FeedData, type Happening, MOST, type Pages, type Summary } from './model';
import { Journal } from './Journal';
import { EventsOnMap } from './OnMap';
import { SignIn } from './parts';
import { Rules } from './Rules';
import { Sources } from './Sources';
import { live, openTab, PERIODS, type Poll, serverNow, type Tab, tellTime, useCommand, usePoll, useServerNow, useWords } from './store';
import './command.css';

const PAGE = 100;
const DAY = 86_400_000;

/** The situation centre, docs/P2_IMMERSIVE.md 6.5: a mode over the usual map. It adds events and a plate; the details are a sheet like the others. */
export default function CommandCenter() {
  const on = useNav((n) => n.events);
  // What one person sees is not left for the next.
  const user = useSession((s) => s.user?.id ?? '');
  return on ? <Center key={user} /> : null;
}

function Center() {
  const w = useWords();
  const lang = useLang();
  const open = useNav((n) => n.panel === 'command');
  const user = useSession((s) => s.user);
  const { tab, filter, event } = useCommand((s) => s);
  const view = useView(filter.where === 'view');
  const ask = () => ({ bbox: view, since: serverNow() - PERIODS[filter.period] });
  const place = `${filter.period} ${filter.where} ${view?.join() ?? ''}`;
  const waiting = filter.where === 'view' && !view;
  const chosen = `${filter.level} ${filter.kinds.join()}`;
  // The list is read only while somebody looks at it.
  const key = waiting || !open ? null : `${place} ${chosen}`;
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
    { id: 'journal', icon: ScrollText, label: channelsDict[lang].journal },
    { id: 'rules', icon: ListChecks, label: w.tabs.rules },
    { id: 'sources', icon: Radio, label: w.tabs.sources },
    { id: 'devices', icon: Truck, label: w.tabs.devices },
  ];
  const body = (id: Tab): ReactNode => {
    if (id === 'feed') return event ? <EventDetail key={event.id} event={event} sources={sources} back /> : <Feed feed={feed} pages={pages} summary={summary} fresh={fresh} />;
    if (id === 'sources') return <Sources summary={summary} />;
    if (id === 'devices') return <Devices />;
    if (!user) return <SignIn text={id === 'journal' ? riskDict[lang].journal.signInText : w.signInText[id]} />;
    if (id === 'journal') return <Journal />;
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
  const count = alerts.data?.open ?? 0;
  useEffect(() => live.set({ now: { summary, open: count, news, seen } }), [summary.data, summary.error, count, news]);
  useEffect(() => () => live.set({ now: null }), []);
  return (
    <>
      {/* The devices stand alone on the map: a hundred earthquakes over them would hide them. */}
      <EventsOnMap marks={marks.data ?? null} sources={sources} quiet={open && tab === 'devices'} />
      {open && (
        <Sheet id={`command-${tab}`} title={w.title} heading={<Checked summary={summary} />} actions={<Full />} mapFirst={event ?? undefined} onClose={closePanel}>
          <div className="command">
            {switcher(tabs, tab)}
            {body(tab)}
          </div>
        </Sheet>
      )}
    </>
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

function Checked({ summary }: { summary: Poll<Summary> }) {
  const w = useWords();
  const t = useT();
  const lang = useLang();
  const now = useServerNow();
  return summary.data ? <p className="muted small">{w.updated(relative(summary.at, t, lang, now))}</p> : null;
}

/** For a screen on the wall. Leaves with the sheet's button or Esc, not with the sheet. */
function Full() {
  const w = useWords();
  const [full, setFull] = useState(!!document.fullscreenElement);
  useEffect(() => {
    const look = () => setFull(!!document.fullscreenElement);
    document.addEventListener('fullscreenchange', look);
    return () => document.removeEventListener('fullscreenchange', look);
  }, []);
  if (!document.fullscreenEnabled) return null;
  return <IconButton label={full ? w.unfull : w.full} icon={full ? Minimize : Maximize} onClick={() => void (full ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(() => {})} />;
}
