import type { Bounds, EventsOverlay, JafariMap, Language, LngLat, Playback } from '@jafari/maps';
import { historyDict } from '../../i18n/nano-history';
import { dayTime, num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { isAbort } from '../../lib/api';
import { createStore, type Store } from '../../lib/store';
import { getFeed, getSummary, type Happening, MOST } from '../command/model';
import type { Kind } from './ask-history';
import { areaOf, placeOf, whereWas } from './answers';
import { magnitude, type Place, squareAround } from './facts';
import { WHOLE } from './camera';
import { apart, shotsOf } from './show';
import type { Stop } from './store';
import { turn } from './turn';
import type { Answer, Doing, Reel } from './turns';

const DAY = 86_400_000;
/** The whole time passes in so long at the usual speed, ms. */
const PASSES = 30_000;
/** An event flares up for so long, ms of the show. */
const FLARE = 1300;
/** Of the list: 60 000 events; older ones are not asked for. */
const PAGES = 120;
const BINS = 60;
export const SPEEDS = [1, 2, 4] as const;
export const OVERLAY = 'nano-history';

// ------------------------------------------------------------------- data --
export interface Told {
  kind: Kind;
  /** By time. */
  events: readonly Happening[];
  from: number;
  to: number;
  /** Whole days the data reach over. */
  days: number;
  cut: boolean;
}

/**
 * A source of one country may reach further back than the one of the whole Earth: a week of the world with nothing but Kazakhstan in it
 * would be a lie. The time begins where the sources with most of the events do.
 */
export function honest(events: readonly Happening[], asked: number, now: number): { from: number; days: number } {
  const by = new Map<string, { n: number; first: number }>();
  for (const e of events) {
    const s = by.get(e.source) ?? { n: 0, first: Infinity };
    by.set(e.source, { n: s.n + 1, first: Math.min(s.first, e.at) });
  }
  const main = [...by.values()].filter((s) => s.n >= events.length * 0.3);
  const first = Math.max(now - asked * DAY, Math.min(now, ...main.map((s) => s.first)));
  const days = Math.max(1, Math.round((now - first) / DAY));
  // A quiet day at the start is not a gap in the data.
  return days >= asked * 0.9 ? { from: now - asked * DAY, days: asked } : { from: first, days };
}

export async function load(kind: Kind, days: number, bbox: Bounds, has: (p: LngLat) => boolean, signal: AbortSignal): Promise<Told> {
  const events: Happening[] = [];
  const ids = new Set<string>();
  const since = Date.now() - days * DAY;
  // Tens of thousands of fires: four parts of the planet side by side instead of one long queue.
  const world = bbox[0] <= -180 && bbox[2] >= 180;
  const parts: Bounds[] = world ? [-180, -90, 0, 90].map((w) => [w, -90, w + 90, 90]) : [bbox];
  let now = 0;
  let pages = 0;
  /** Older than this not every part has told everything. */
  let sure = -Infinity;
  await Promise.all(
    parts.map(async (box) => {
      let after: string | undefined;
      for (;;) {
        const page = await getFeed({ bbox: box, since, kinds: [kind] }, MOST, signal, after);
        pages++;
        now = Math.max(now, page.now);
        for (const e of page.events) if (!ids.has(e.id) && ids.add(e.id) && has(e.position)) events.push(e);
        if (!page.next) return;
        after = page.next;
        if (pages >= PAGES) return void (sure = Math.max(sure, page.events.at(-1)?.at ?? now));
      }
    }),
  );
  const cut = sure > -Infinity;
  const { from, days: is } = cut ? { from: sure, days: Math.max(1, Math.round((now - sure) / DAY)) } : honest(events, days, now);
  return { kind, events: events.filter((e) => e.at >= from && e.at <= now).sort((a, b) => a.at - b.at), from, to: now, days: is, cut };
}

/** Of a magnitude or of a power in MW. */
export function drawn({ kind, events }: Pick<Told, 'kind' | 'events'>): EventsOverlay {
  const quake = kind === 'earthquake';
  const v = events.map((e) => e.value ?? 0);
  return {
    type: 'events', color: '#ffd166', order: 25,
    coordinates: events.map((e) => e.position),
    times: events.map((e) => e.at),
    colors: v.map((x) => (quake ? (x >= 6 ? '#ff4d5e' : x >= 4.5 ? '#ff9f43' : '#ffd166') : x >= 300 ? '#ff4d5e' : x >= 50 ? '#ff9f43' : '#ffc457')),
    widths: v.map((x) => (quake ? Math.min(22, 3 + Math.max(0, x - 2) ** 1.5 * 1.9) : x >= 300 ? 9 : x >= 50 ? 6 : 3.4)),
    waves: v.map((x) => (quake ? (x >= 4.5 ? Math.min(110, 18 + (x - 4.5) * 34) : 0) : x >= 300 ? 34 : 0)),
  };
}

// ------------------------------------------------------------------ player --
export interface Moment {
  at: number;
  n: number;
  /** The strongest one so far. */
  best: Happening | null;
  playing: boolean;
  speed: (typeof SPEEDS)[number];
}
/** The time of the show and what stands on the map by then. It outlives its card: "closer" leaves the card for a moment. */
export class Player {
  readonly state: Store<Moment>;
  readonly bars: number[];
  private readonly times: Float64Array;
  private readonly best: Int32Array;
  private map: JafariMap | null = null;
  private frame = 0;
  private last = 0;
  private at: number;
  private told = 0;
  private spin: Playback | null = null;
  private readonly overlay: EventsOverlay;

  constructor(readonly what: Told, private readonly world: boolean) {
    const { events, from, to } = what;
    this.times = Float64Array.from(events, (e) => e.at);
    this.best = new Int32Array(events.length);
    events.forEach((e, i) => (this.best[i] = i && (events[this.best[i - 1]!]!.value ?? 0) >= (e.value ?? 0) ? this.best[i - 1]! : i));
    this.bars = Array.from({ length: BINS }, () => 0);
    for (const e of events) this.bars[Math.min(BINS - 1, Math.floor(((e.at - from) / (to - from || 1)) * BINS))]!++;
    this.overlay = drawn(what);
    this.at = from;
    this.state = createStore<Moment>({ at: from, n: 0, best: null, playing: false, speed: 1 });
  }

  /** How many have happened by a moment. */
  private count(at: number) {
    let [a, b] = [0, this.times.length];
    while (a < b) {
      const m = (a + b) >> 1;
      if (this.times[m]! <= at) a = m + 1;
      else b = m;
    }
    return a;
  }

  attach(map: JafariMap) {
    this.map = map;
    map.setOverlay(OVERLAY, this.overlay);
    this.show(this.at);
  }
  detach() {
    this.stop();
    this.map?.setOverlay(OVERLAY, null);
    this.map = null;
  }

  /** The map follows at once, the numbers ten times a second: more often nobody reads them. */
  show(at: number, quiet = false) {
    const { from, to } = this.what;
    this.at = Math.min(to, Math.max(from, at));
    this.map?.setOverlayTime(OVERLAY, this.at, { flare: ((to - from) / PASSES) * FLARE, rest: 0.6 });
    const now = performance.now();
    if (quiet && now - this.told < 100 && this.at < to) return;
    this.told = now;
    const n = this.count(this.at);
    this.state.set({ at: this.at, n, best: n ? this.what.events[this.best[n - 1]!]! : null });
  }

  play(spin = this.world) {
    if (this.state.get().playing || !this.map) return;
    if (this.at >= this.what.to) this.show(this.what.from);
    this.state.set({ playing: true });
    this.last = 0;
    // Once round while the time passes: every ocean has its turn.
    if (spin && this.map.camera().zoom < 3.2) this.spin = turn(this.map, 360_000 / PASSES);
    const step = (now: number) => {
      const passed = this.last ? Math.min(100, Math.max(0, now - this.last)) : 0;
      this.last = now;
      const { from, to } = this.what;
      this.show(this.at + (passed * this.state.get().speed * (to - from)) / PASSES, true);
      if (this.at >= to) return this.stop();
      this.frame = requestAnimationFrame(step);
    };
    this.frame = requestAnimationFrame(step);
  }
  stop() {
    cancelAnimationFrame(this.frame);
    this.spin?.stop();
    this.spin = null;
    if (this.state.get().playing) this.state.set({ playing: false });
  }
  /** The whole time once more, led by the clock of a film. */
  reel(title: string, note: string, place: Place | null, lang: Language): Reel {
    const { kind, from, to } = this.what;
    const stop: Stop = { key: 'history', title: '', sub: title, facts: [], note, place: null };
    const say = historyDict[lang];
    const tick = (k: number) => {
      // The last moment stands for a while.
      this.show(from + (to - from) * Math.min(1, k * 1.08));
      const { at, n, best } = this.state.get();
      stop.title = dayTime(lang, at);
      stop.facts = [{ id: 'count', label: say.count[kind], value: n, digits: 0, unit: '' }, ...(best?.value ? [{ id: 'best', label: say.best, value: best.value, digits: kind === 'earthquake' ? 1 : 0, unit: kind === 'earthquake' ? '' : unitName('MW', lang), ...(kind === 'earthquake' && { sign: 'M\u00A0' }) }] : [])];
    };
    let at = from;
    const before = () => {
      at = this.state.get().at;
      this.stop();
    };
    return { title, sub: '', before, after: () => this.show(at), scenes: [{ stop, tick, speed: 360_000 / PASSES, turns: PASSES, shots: (c) => (place ? shotsOf({ ...place, bounds: place.bounds ?? squareAround(place.at, 600) }, c, true).slice(0, -1) : [{ center: [c.center[0], 12], zoom: WHOLE, pitch: 0, bearing: 0, ms: 800 }]) }] };
  }
  speed(speed: Moment['speed']) {
    this.state.set({ speed });
  }
}

// ----------------------------------------------------------------- asking --
export const strength = (e: Happening, lang: Language) => (e.kind === 'earthquake' ? magnitude(e, lang) : e.value === null ? '' : `${num(lang, e.value)}\u00A0${unitName('MW', lang)}`);

export async function history(kind: Kind, asked: number, where: string | null, d: Doing) {
  const { lang, signal } = d;
  const say = historyDict[lang];
  const place: Place | null = where ? await placeOf(where, d).catch((e) => (isAbort(e) ? Promise.reject(e) : null)) : null;
  // The search says what it has not found.
  if (where && !place) return d.run({ do: 'fly', places: [where], topic: null });
  const area = place ? await areaOf(place, 300, kind === 'earthquake' ? 100 : 0) : null;
  const summary = await getSummary({ bbox: null, since: Date.now() - DAY, kinds: [kind] }, signal);
  const sources = summary.sources.filter((s) => s.kind === kind && s.enabled && s.loaded && s.status !== 'unavailable');
  if (!sources.length) return d.fail();
  const told = await load(kind, asked, area?.box ?? [-180, -85, 180, 85], area?.has ?? (() => true), signal);
  const at = place ? ` · ${place.name}` : '';
  const used = new Set(told.events.map((e) => e.source));
  const note = [...new Set(sources.filter((s) => !used.size || used.has(s.id)).map((s) => s.attribution))].join('; ');
  if (!told.events.length) {
    return d.answer({ title: `${say.none[kind]}${at}`, text: say.noneText(say.days(asked)), note });
  }
  const { default: HistoryCard } = await import('./HistoryCard');
  const greatest = apart([...told.events].sort((a, b) => (b.value ?? 0) - (a.value ?? 0)), 5);
  const names = await Promise.all(greatest.map((e) => whereWas(e, d)));
  await d.stage(place);
  const player = new Player(told, !place);
  const answer: Answer = {
    title: say.title[kind](say.days(told.days), at),
    text: [told.days < asked && !told.cut && say.fewer(say.days(told.days), say.days(asked)), told.cut && say.cut, greatest[0]?.value && say.strongest[kind](strength(greatest[0], lang), names[0]!), kind === 'fire' && say.notFires].filter(Boolean).join(' '),
    rows: greatest.map((e, i) => ({ name: `${names[i]} · ${dayTime(lang, e.at)}`, value: strength(e, lang), place: { name: names[i]!, at: e.position, class: 'event', bounds: null, land: null } })),
    note,
    lead: () => HistoryCard({ player }),
    reel: () => player.reel(answer.title, note, place, lang),
  };
  d.answer(answer);
}

/** Only storms that go on now have a path in the data. */
export async function stormHistory(d: Doing) {
  const say = historyDict[d.lang];
  const now = await getFeed({ bbox: null, since: Date.now() - 7 * DAY, kinds: ['storm'] }, 50, d.signal);
  if (!now.events.length) {
    await d.stage(null);
    return d.answer(say.noStorms);
  }
  await d.run({ do: 'show', places: [], topic: 'storms' });
  if (!d.signal.aborted) d.answer({ ...say.storms, rows: now.events.slice(0, 5).map((e) => ({ name: e.names[d.lang] ?? e.names.en ?? '', value: dayTime(d.lang, e.at), place: { name: e.names.en ?? '', at: e.position, class: 'event', bounds: null, land: null } })), note: 'NOAA NHC, NASA EONET' });
}
