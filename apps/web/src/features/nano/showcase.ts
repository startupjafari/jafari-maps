import type { JafariMap, Language, LngLat, Playback, Shot } from '@jafari/maps';
import { deckDict } from '../../i18n/nano-deck';
import { makeFormat } from '../../i18n/quantities';
import { nanoDict } from '../../i18n/nano';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { t } from '../../i18n';
import { settings } from '../../lib/settings';
import { createStore } from '../../lib/store';
import { cameraStore, mapState } from '../../map/controller';
import { getFeed, type Happening } from '../command/model';
import { CITIES } from './cities';
import { eventName, forecastAt, magnitude } from './facts';
import { closeNano } from './show';
import type { Topic } from './plan';

export interface Shown {
  kind: string;
  title: string;
  lines: string[];
  /** The clock of the place. */
  zone: string | null;
  note: string;
}
export const showcase = createStore<{ on: boolean; now: Shown | null; n: number }>({ on: false, now: null, n: 0 });

/** Whose own clock is known: a time counted from the longitude would be wrong by an hour or two. */
const ZONES: Record<string, string> = {
  Almaty: 'Asia/Almaty', Astana: 'Asia/Almaty', Moscow: 'Europe/Moscow', Shanghai: 'Asia/Shanghai', Delhi: 'Asia/Kolkata', 'New York': 'America/New_York', 'Los Angeles': 'America/Los_Angeles', Toronto: 'America/Toronto', Tokyo: 'Asia/Tokyo',
  Sydney: 'Australia/Sydney', 'São Paulo': 'America/Sao_Paulo', 'Rio de Janeiro': 'America/Sao_Paulo', Istanbul: 'Europe/Istanbul', Berlin: 'Europe/Berlin', Paris: 'Europe/Paris', London: 'Europe/London', Rome: 'Europe/Rome', Madrid: 'Europe/Madrid',
  Tashkent: 'Asia/Tashkent', Seoul: 'Asia/Seoul', 'Mexico City': 'America/Mexico_City', 'Buenos Aires': 'America/Argentina/Buenos_Aires', 'Cape Town': 'Africa/Johannesburg', Cairo: 'Africa/Cairo', Jakarta: 'Asia/Jakarta',
};
const TOPIC: Partial<Record<Happening['kind'], Topic>> = { earthquake: 'quakes', fire: 'fires', storm: 'storms', volcano: 'volcanoes' };
const HOUR = 3_600_000;
/** How long one place is looked at after the flight, ms. */
const LOOK = 9000;
const FRESH = 10 * 60_000;

/** An event after every two cities, and never the same city twice until all were shown. */
export function order(cities: number, events: number, from = 0): { is: 'city' | 'event'; n: number }[] {
  const out: { is: 'city' | 'event'; n: number }[] = [];
  let e = 0;
  for (let i = 0; i < cities; i++) {
    out.push({ is: 'city', n: (i + from) % cities });
    if (events && i % 2) out.push({ is: 'event', n: e++ % events });
  }
  return out;
}

async function greatest(signal: AbortSignal): Promise<Happening[]> {
  const kinds = ['earthquake', 'storm', 'volcano'] as const;
  const feed = await Promise.all(kinds.map((k) => getFeed({ bbox: null, since: Date.now() - (k === 'earthquake' ? 24 : 72) * HOUR, kinds: [k], level: 'warning' }, 50, signal).then((f) => f.events.sort((a, b) => (b.value ?? 0) - (a.value ?? 0)).slice(0, 4), () => [])));
  // One of each kind after another.
  return [0, 1, 2, 3].flatMap((i) => feed.flatMap((l) => l[i] ?? []));
}

async function cityShown(i: number, lang: Language, signal: AbortSignal): Promise<{ at: LngLat; shown: Shown }> {
  const c = OF[i]!;
  const f = await forecastAt(c.at, signal);
  const v = f?.times.find((x) => x.at >= Date.now() - 1.5 * HOUR)?.values;
  const fact = nanoDict[lang].facts;
  const lines = (['temperature', 'wind'] as const).flatMap((id) => {
    const unit = f?.fields.find((x) => x.id === id)?.unit;
    return v?.[id] && unit ? [`${fact[id]} ${num(lang, v[id].value).replace('-', '−')}\u00A0${unitName(unit, lang)}`] : [];
  });
  return { at: c.at, shown: { kind: deckDict[lang].showcase.city, title: c.names[lang], lines: lines.length ? [lines.join(' · ')] : [], zone: ZONES[c.names.en]!, note: lines.length ? 'ECMWF' : '' } };
}
const OF = CITIES.filter((c) => ZONES[c.names.en]);

function eventShown(e: Happening, lang: Language): Shown {
  const topic = TOPIC[e.kind];
  const f = makeFormat(lang, t().units);
  return { kind: deckDict[lang].showcase.now, title: [magnitude(e, lang), eventName(e, lang)].filter(Boolean).join(' · ') || (topic ? nanoDict[lang].topics[topic] : ''), lines: [[topic && nanoDict[lang].topics[topic], f.date(e.at, true)].filter(Boolean).join(' · ')], zone: null, note: e.source.startsWith('usgs') ? 'USGS' : e.source.startsWith('emsc') ? 'EMSC' : e.source.startsWith('tropical') ? 'NOAA' : e.source };
}

let stop: (() => void) | null = null;
let flying: Playback | null = null;
export const closeShowcase = () => stop?.();

const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
const flight = (at: LngLat, from: number, event: boolean): Shot[] => {
  const [far, near] = event ? [3.2, 6.6] : [2.6, 14.6];
  if (calm()) return [{ center: at, zoom: near, pitch: 0, bearing: 0, ms: 0 }];
  return [{ center: at, zoom: Math.min(far, from), pitch: 0, bearing: 0, ms: 4500 }, { center: at, zoom: near, pitch: event ? 35 : 58, bearing: -20, ms: 6500 }, { center: at, zoom: near + 0.3, pitch: event ? 40 : 62, bearing: 25, ms: LOOK + 3000 }];
};

/** Goes round by itself until somebody touches the screen. */
export function openShowcase() {
  const { map } = mapState.get();
  if (!map || stop) return;
  const lang = settings.get().language;
  const before = cameraStore.get();
  const over = new AbortController();
  const { signal } = over;
  closeNano();
  const root = document.documentElement;
  root.toggleAttribute('data-showcase', true);
  showcase.set({ on: true, now: null, n: 0 });

  let lock: WakeLockSentinel | null = null;
  const awake = () => {
    if (document.visibilityState !== 'visible' || (lock && !lock.released)) return;
    navigator.wakeLock?.request('screen').then((l) => (signal.aborted ? void l.release() : (lock = l)), () => {});
  };
  awake();
  document.addEventListener('visibilitychange', awake, { signal });
  // Without a press a browser refuses: then it is as large as its window.
  void root.requestFullscreen?.().catch(() => {});
  const leave = () => stop?.();
  document.addEventListener('fullscreenchange', () => !document.fullscreenElement && leave(), { signal });
  // The key or the press that has opened it must not close it.
  const opened = performance.now();
  for (const kind of ['pointerdown', 'keydown'] as const)
    addEventListener(kind, (e) => {
      e.stopPropagation();
      e.preventDefault();
      if (performance.now() - opened > 800) leave();
    }, { signal, capture: true });
  stop = () => {
    stop = null;
    over.abort();
    flying?.stop();
    flying = null;
    void lock?.release().catch(() => {});
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    root.toggleAttribute('data-showcase', false);
    showcase.set({ on: false, now: null, n: 0 });
    map.easeTo(before, 600);
  };
  void round(map, lang, signal);
}

async function round(map: JafariMap, lang: Language, signal: AbortSignal) {
  let events: Happening[] = [];
  let asked = 0;
  let n = 0;
  const first = Math.floor(Math.random() * OF.length);
  while (!signal.aborted) {
    for (const x of order(OF.length, 12, first)) {
      if (Date.now() - asked > FRESH) {
        asked = Date.now();
        // The first city does not wait for them. Without a connection the last ones are not told as those of now.
        void greatest(signal).then((l) => (events = l));
      }
      if (signal.aborted) return;
      const e = x.is === 'event' ? events[x.n % Math.max(1, events.length)] : null;
      if (x.is === 'event' && !e) continue;
      const { at, shown } = e ? { at: e.position, shown: eventShown(e, lang) } : await cityShown(x.n, lang, signal);
      if (signal.aborted) return;
      showcase.set({ now: null });
      const center: LngLat = at;
      flying = map.play(flight(center, map.camera().zoom, !!e), { onShot: (i) => i === (calm() ? 0 : 1) && showcase.set({ now: shown, n: ++n }) });
      await flying.done;
      if (calm()) showcase.set({ now: shown, n: ++n });
      if (calm() && !signal.aborted) await new Promise((r) => setTimeout(r, LOOK * 1.5));
    }
  }
}
