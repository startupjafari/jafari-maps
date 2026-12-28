import type { Language, LngLat } from '@jafari/maps';
import { api } from '../../lib/api';
import { isLngLat, isObject, load, save } from '../../lib/storage';
import { createStore } from '../../lib/store';
import { type Happening, readFeed } from '../command/model';
import type { Outlook } from './judge';
import { threats } from './mine-check';
import { AROUND, type Hazard, HAZARDS } from './mine-events';
import type { Objects } from './mine-objects';

/* The brief of a day as facts. The server and this page make the same shape, so one card and one report show both. */

export interface Near {
  name: string;
  at: LngLat;
  km: number;
  n: number;
  event: Happening;
}
export interface Cell {
  /** The first of the objects there, and how many share the weather. */
  name: string;
  at: LngLat;
  n: number;
  outlook: Outlook;
}
export interface Brief {
  /** `2026-12-27` by the clock of the person. */
  day: string;
  made: number;
  server: boolean;
  objects: number;
  /** Layers that were too large, and objects without a forecast. */
  skipped: number;
  missing: number;
  weather: Cell[] | null;
  /** Kinds without data are not here: nothing is known of them. */
  events: { of: Hazard; /** No source of it is fresh: that nothing is near is not known. */ old: boolean; km: number; objects: number; hits: Near[] }[];
  sources: string[];
}

const text = (v: unknown) => (typeof v === 'string' ? v : '');
const fresh = (status: unknown) => status === 'current' || status === 'local';
const number = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : 0);
const list = (v: unknown) => (Array.isArray(v) ? v.filter(isObject) : []);
const time = (v: unknown) => Date.parse(text(v)) || 0;

export function readBrief(v: unknown): Brief {
  const o = isObject(v) ? v : {};
  const w = isObject(o.weather) ? o.weather : null;
  const events = list(o.events).flatMap((e): Brief['events'] => {
    const of = HAZARDS.find((h) => AROUND[h].kind === e.kind);
    if (!of) return [];
    const hits = list(e.hits).flatMap((h): Near[] => {
      const [event] = readFeed({ events: [h.event] }).events;
      return event && isLngLat(h.position) ? [{ name: text(h.name), at: h.position, km: number(h.km), n: number(h.events), event }] : [];
    });
    return [{ of, old: !list(e.sources).some((s) => fresh(s.status)), km: number(e.radius_km), objects: number(e.objects), hits }];
  });
  return {
    day: text(o.day), made: time(o.created), server: true, objects: number(o.objects), skipped: number(o.skipped_layers), missing: number(w?.missing),
    weather: w && list(w.cells).flatMap((c): Cell[] => {
      const x = isObject(c.outlook) ? c.outlook : {};
      return isLngLat(c.position) ? [{ name: text(c.name), at: c.position, n: number(c.objects), outlook: { min: number(x.min), max: number(x.max), gusts: number(x.gusts), rain: number(x.rain), snow: number(x.snow), clouds: 100 } }] : [];
    }),
    events,
    sources: [...new Set([...list(o.events).flatMap((e) => list(e.sources).map((s) => text(s.attribution))), text(w?.attribution)])].filter(Boolean),
  };
}

export const today = (t = new Date()) => `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, '0')}-${String(t.getDate()).padStart(2, '0')}`;

/** The same made here, of whatever the user has. */
export async function makeBrief(o: Objects, lang: Language, signal: AbortSignal): Promise<Brief> {
  const { list: worst, checked, outlooks } = await threats(o, lang, signal, { hours: 24, back: { quakes: 1, storms: 7, volcanoes: 7 } });
  const cells = new Map<Outlook, Cell>();
  outlooks.forEach((w, i) => {
    if (!w) return;
    const cell = cells.get(w);
    if (cell) cell.n++;
    else cells.set(w, { name: o.list[i]!.name, at: o.list[i]!.at, n: 1, outlook: w });
  });
  return {
    day: today(), made: Date.now(), server: false, objects: o.list.length, skipped: o.heavy, missing: outlooks.filter((w) => !w).length,
    weather: cells.size ? [...cells.values()] : null,
    events: checked.known.known.map((h) => {
      // A strong shock farther off matters more than a weak one next door.
      const strong = new Map(worst.flatMap((x) => (x.of === h && x.hit ? [[x.object, x.hit]] : [])));
      const hits = checked.hits.get(h)!.map((x) => ({ ...(strong.get(x.object) ?? x), n: x.n })).sort((a, b) => a.km - b.km);
      return { of: h, old: !checked.known.sources.some((s) => s.kind === AROUND[h].kind && fresh(s.status)), km: AROUND[h].km, objects: hits.length, hits: hits.slice(0, 500).map((x) => ({ name: o.list[x.object]!.name, at: o.list[x.object]!.at, km: x.km, n: x.n, event: x.event })) };
    }),
    sources: [...new Set([...checked.known.sources.map((s) => s.attribution), ...(cells.size ? ['ECMWF'] : [])])],
  };
}

// ------------------------------------------------------------ on the server --

export interface Plan {
  hour: number;
  offset_minutes: number;
  zone: string;
  places: boolean;
  layers: string[];
  /** Also as a letter, in this language. */
  mail: boolean;
  lang: Language;
}
const readPlan = (v: unknown): Plan | null => {
  const p = isObject(v) && isObject(v.plan) ? v.plan : null;
  return p && { hour: number(p.hour), offset_minutes: number(p.offset_minutes), zone: text(p.zone), places: p.places === true, layers: Array.isArray(p.layers) ? p.layers.filter((l) => typeof l === 'string') : [], mail: p.mail === true, lang: p.lang === 'kk' || p.lang === 'en' ? p.lang : 'ru' };
};
export const getPlan = (signal?: AbortSignal) => api<unknown>('/briefs/plan', { signal }).then(readPlan);
export const setPlan = (p: Plan) => api<unknown>('/briefs/plan', { method: 'PUT', body: p }).then(readPlan);
export const stopPlan = () => api('/briefs/plan', { method: 'DELETE' });
export const getBriefs = (signal?: AbortSignal) => api<unknown>('/briefs', { signal }).then((v) => list(v).map((b) => text(b.day)).filter(Boolean));
export const getBrief = (day: string, signal?: AbortSignal) => api<unknown>(`/briefs/${encodeURIComponent(day)}`, { signal }).then(readBrief);
/** East of UTC, as the server counts. */
export const clock = () => ({ offset_minutes: -new Date().getTimezoneOffset(), zone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC' });

// ----------------------------------------------------------- in the browser --

interface Kept {
  /** Offer the brief when the map is first opened on a day. */
  on: boolean;
  /** The day it was offered last. */
  day: string;
}
const isKept = (v: unknown): v is Kept => isObject(v) && typeof v.on === 'boolean' && typeof v.day === 'string';
export const kept = createStore<Kept>(load('nanoBrief', isKept, { on: false, day: '' }));
export function keep(patch: Partial<Kept>) {
  kept.set(patch);
  save('nanoBrief', kept.get());
}
