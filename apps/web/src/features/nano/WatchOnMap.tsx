import type { Language, PointsOverlay } from '@jafari/maps';
import { IconButton, toast } from '@jafari/maps-ui';
import { BellRing, CalendarClock, ChevronRight, X } from 'lucide-react';
import { useEffect, useMemo, useRef } from 'react';
import { useLang } from '../../i18n';
import { briefDict } from '../../i18n/nano-brief';
import { watchDict } from '../../i18n/nano-watch';
import { useSession } from '../../lib/session';
import { mapState, useMap, useOverlay } from '../../map/controller';
import { clock, getBriefs, getPlan, kept, setPlan, today } from './brief-data';
import { SIGNS } from './MineOnMap';
import { forget, type News, tell, useWatch, watch } from './watch-store';
import './watch.css';

const EVERY = 60_000;

function fly(n: News) {
  watch.set({ spot: n });
  mapState.get().map?.flyTo({ center: n.at, zoom: 8 });
}

/** On the first visit of a day: is there a brief, or may one be offered? Asked once for a page. */
function useBrief() {
  const lang = useLang();
  const status = useSession((s) => s.status);
  const user = useSession((s) => s.user?.id ?? null);
  useEffect(() => {
    if (status !== 'ready') return;
    const ctl = new AbortController();
    const find = async (): Promise<'server' | 'here' | null> => {
      if (!user) return kept.get().on && kept.get().day !== today() ? 'here' : null;
      const plan = await getPlan(ctl.signal);
      if (!plan) return null;
      // The clocks have changed there, or the person is somewhere else now.
      if (plan.offset_minutes !== clock().offset_minutes) await setPlan({ ...plan, ...clock() });
      return kept.get().day !== today() && (await getBriefs(ctl.signal)).includes(today()) ? 'server' : null;
    };
    find().then(
      (brief) => {
        if (ctl.signal.aborted) return;
        watch.set({ brief });
        if (brief) toast(briefDict[lang].ready, { action: { label: briefDict[lang].open, run: () => showBrief(lang) } });
      },
      // Without it the map is whole; the brief can still be asked for.
      () => undefined,
    );
    return () => ctl.abort();
    // Another language is no reason to ask again.
  }, [status, user]);
}
async function openIt(lang: Language) {
  const d = briefDict[lang];
  if (watch.get().brief === 'server') return (await import('./brief')).openBrief(today(), lang);
  (await import('./start')).openNano();
  await (await import('./show')).show(d.phrase);
}
const showBrief = (lang: Language) => void openIt(lang).catch(() => toast(briefDict[lang].failed, { tone: 'error' }));

/** Looks once a minute while anything is watched; draws only what was pressed. */
export default function WatchOnMap() {
  const lang = useLang();
  useBrief();
  const active = useWatch((s) => s.list.length > 0);
  const list = useWatch((s) => s.list);
  const spot = useWatch((s) => s.spot);
  const now = useRef(() => {});
  useEffect(() => {
    if (!active) return;
    const ctl = new AbortController();
    let [busy, again] = [false, false];
    const look = async () => {
      if (busy) return void (again = true);
      // Nobody would see it, unless the browser may tell of it.
      if (document.hidden && !watch.get().notify) return;
      busy = true;
      try {
        const { lookAround } = await import('./watch-run');
        const news = await lookAround(lang, ctl.signal);
        if (!ctl.signal.aborted && news.length) say(news, lang);
      } catch (e) {
        // The next minute asks again, and what came in between is still new then.
        if (!ctl.signal.aborted) console.warn('The look at what is watched failed:', e);
      }
      busy = false;
      if (again && !ctl.signal.aborted) ((again = false), void look());
    };
    now.current = () => void look();
    const timer = setInterval(() => void look(), EVERY);
    const seen = () => !document.hidden && void look();
    document.addEventListener('visibilitychange', seen);
    return () => {
      ctl.abort();
      clearInterval(timer);
      document.removeEventListener('visibilitychange', seen);
    };
  }, [active, lang]);
  // What is there when a watch begins has to be known at once, or the first minute is lost.
  useEffect(() => now.current(), [list]);
  const overlay = useMemo((): PointsOverlay | null => (spot ? { type: 'points', coordinates: [spot.at], icons: [SIGNS[spot.hazard][0]], color: SIGNS[spot.hazard][1], width: 32, outline: { color: '#ffffff', width: 2 }, order: 24 } : null), [spot]);
  useOverlay('nano-watch', overlay);
  return null;
}

function say(news: readonly News[], lang: Language) {
  const d = watchDict[lang];
  tell(news);
  const [first] = news;
  const text = `${first!.title}: ${first!.text}${news.length > 1 ? `, ${d.more(news.length - 1)}` : ''}`;
  toast(text, { action: { label: d.show, run: () => fly(first!) } });
  if (document.hidden && watch.get().notify && 'Notification' in window && Notification.permission === 'granted') {
    try {
      const n = new Notification(first!.title, { body: first!.text, tag: first!.id });
      n.onclick = () => {
        window.focus();
        fly(first!);
        n.close();
      };
    } catch {
      // Chrome on Android has them only from a service worker; the message on the map is there.
    }
  }
}

/** What is new, as lines in the panel of Nano. */
export function WatchPlate() {
  const lang = useLang();
  const d = watchDict[lang];
  const news = useWatch((s) => s.news);
  const brief = useWatch((s) => s.brief);
  const map = useMap();
  if (!map || (!news.length && !brief)) return null;
  if (!news.length)
    return (
      <section className="watch watch--news watch--brief">
        <ul>
          <li>
            <button type="button" onClick={() => showBrief(lang)}>
              <CalendarClock size={18} aria-hidden />
              <div>
                <strong>{briefDict[lang].ready}</strong>
              </div>
              <ChevronRight size={18} aria-hidden />
            </button>
          </li>
        </ul>
      </section>
    );
  return (
    <section className="watch watch--news" aria-label={d.news}>
      <header>
        <BellRing size={18} aria-hidden />
        <strong>{d.news}</strong>
        <IconButton label={d.clear} icon={X} onClick={() => forget()} />
      </header>
      <ul>
        {news.slice(0, 5).map((n) => (
          <li key={n.id}>
            <button type="button" onClick={() => fly(n)}>
              <div>
                <strong>{n.title}</strong>
                <span>{n.text}</span>
              </div>
              <ChevronRight size={18} aria-hidden />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
