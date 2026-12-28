import type { Language, LngLat } from '@jafari/maps';
import { api, ApiError, type ElevationProfile } from '../../lib/api';
import { isLngLat, isObject } from '../../lib/storage';
import type { Track } from './ephemeris';

/* Answers of docs/MOON.md §4. They come from files built elsewhere: what has another shape than expected is left out, never guessed. */

export type Words = Partial<Record<Language, string>>;
export const say = (w: Words | null | undefined, l: Language, or = '') => w?.[l] || w?.en || w?.ru || Object.values(w ?? {})[0] || or;

export interface Source {
  id: string;
  product?: string;
  url?: string;
  citation?: string;
  license?: string;
  attribution?: string;
}
export type FrameName = 'main' | 'north' | 'south';
export type Frames = Partial<Record<FrameName, { min_zoom: number; max_zoom: number }>>;
export type Legend =
  | { kind: 'ramp'; unit: string; stops: readonly (readonly [number, string])[] }
  | { kind: 'classes'; items: readonly { color: string; names: Words; code?: string | number }[] };
export const GROUPS = ['imagery', 'relief', 'geology', 'minerals', 'ice', 'hydrogen', 'temperature', 'gravity', 'light', 'places'] as const;
export type Group = (typeof GROUPS)[number];
export interface BodyLayer {
  id: string;
  group: Group | (string & {});
  names: Words;
  description?: Words | null;
  frames: Frames;
  coverage?: string | Words | null;
  default_opacity?: number;
  base?: boolean;
  legend?: Legend | null;
  values?: { scale: number; offset: number; unit: string; decimals?: number } | null;
  resolution_m?: number | null;
  acquired?: readonly string[] | null;
  published?: string | null;
  source: Source;
  processing?: Words | null;
  caveat?: Words | null;
}
export interface BodyInfo {
  body: { id: string; radius: number; crs?: string };
  layers: BodyLayer[];
  missions: boolean;
  ephemeris: { from: number; to: number } | null;
}

const path = (body: string) => `/planets/${encodeURIComponent(body)}`;
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const str = (v: unknown): string | null => (typeof v === 'string' && v ? v : null);
const words = (v: unknown): Words => (typeof v === 'string' ? { en: v } : isObject(v) ? (v as Words) : {});
const when = (v: unknown): number | null => {
  const t = typeof v === 'number' ? v : Date.parse(String(v ?? ''));
  return Number.isFinite(t) ? t : null;
};
const source = (v: unknown): Source | null => (typeof v === 'string' ? { id: v } : isObject(v) && str(v.id ?? v.product) ? { ...(v as unknown as Source), id: String(v.id ?? v.product) } : null);

export const getBody = (body: string, signal?: AbortSignal): Promise<BodyInfo> =>
  api<Record<string, unknown>>(path(body), { signal }).then((r) => {
    const b = r.body as { id?: unknown; radius?: unknown } | undefined;
    const radius = num(b?.radius);
    if (!radius || radius <= 0) throw new ApiError('bad_response', 200, 'no radius');
    const e = isObject(r.ephemeris) ? { from: when(r.ephemeris.from), to: when(r.ephemeris.to) } : null;
    return {
      body: { ...(b as { crs?: string }), id: body, radius },
      layers: list(r.layers).filter((l): l is BodyLayer => isObject(l) && !!str(l.id) && isObject(l.frames) && Object.keys(l.frames).length > 0 && isObject(l.source)),
      missions: !!r.missions,
      ephemeris: e && e.from !== null && e.to !== null ? { from: e.from, to: e.to } : null,
    };
  });

export const tileUrl = (body: string, version: string, layer: string, frame: FrameName, z: number | string, x: number | string, y: number | string) =>
  `/api/v1${path(body)}/layers/${encodeURIComponent(layer)}/${frame}/${encodeURIComponent(version)}/${z}/${x}/${y}`;
export const photoUrl = (body: string, file: string) => (file.startsWith('/api/') ? file : `/api/v1${path(body)}/photos/${file.replace(/^photos\//, '').split('/').map(encodeURIComponent).join('/')}`);

/** What the layers say at every point; `null`: nothing there. */
export const getValues = (body: string, points: LngLat[], layers: string[], signal?: AbortSignal) =>
  api<{ values: Record<string, (number | null)[]> }>(`${path(body)}/values`, { method: 'POST', body: { points, layers }, signal }).then((r) => r.values);

/* --------------------------------------------------------------- measure */

export interface Measured {
  line: { length_m: number };
  area: { area_m2: number; perimeter_m?: number | null };
  profile: { length_m: number; profile: ElevationProfile };
  crater: { diameter_m?: number | null; rim_m: number | null; floor_m: number | null; depth_m: number | null; method?: Words | string | null; uncertainty_m?: number | null };
}
export const measure = <K extends keyof Measured>(body: string, kind: K, points: LngLat[], signal?: AbortSignal) =>
  api<Measured[K]>(`${path(body)}/measure`, { method: 'POST', body: { kind, points }, signal });

/* --------------------------------------------------------------- objects */

export type Confidence = 'measured' | 'derived' | 'catalogue';
export interface BodyFact {
  value: number | string | Words;
  unit?: string | null;
  source: Source | null;
  confidence: Confidence | null;
}
export interface Photo {
  url: string;
  caption: Words;
  source: Source | null;
  license: string | null;
  credit: string | null;
}
export interface BodyObject {
  id: string;
  class: string;
  names: Words;
  position: LngLat;
  facts: Record<string, BodyFact>;
  photos: Photo[];
  missions: { id: string; names: Words }[];
}
const SURE: readonly Confidence[] = ['measured', 'derived', 'catalogue'];
function fact(v: unknown): BodyFact | null {
  if (!isObject(v)) return null;
  const value = v.value;
  if (!(typeof value === 'number' ? Number.isFinite(value) : typeof value === 'string' ? value : isObject(value))) return null;
  return { value: value as BodyFact['value'], unit: str(v.unit), source: source(v.source), confidence: SURE.find((c) => c === v.confidence) ?? null };
}
export const getObject = (body: string, id: string, signal?: AbortSignal): Promise<BodyObject> =>
  api<Record<string, unknown>>(`${path(body)}/objects/${encodeURIComponent(id)}`, { signal }).then((r) => {
    if (!isLngLat(r.position)) throw new ApiError('bad_response', 200, 'no position');
    const facts: Record<string, BodyFact> = {};
    for (const [k, v] of Object.entries(isObject(r.facts) ? r.facts : r)) {
      const f = fact(v);
      if (f) facts[k] = f;
    }
    return {
      id,
      class: str(r.class) ?? 'planet_feature',
      names: { ...(str(r.name) ? { en: str(r.name)! } : {}), ...words(r.names) },
      position: r.position,
      facts,
      photos: list(r.photos).flatMap((p) => {
        const file = isObject(p) ? str(p.url ?? p.file) : null;
        // Only pictures of this server: nothing else may be asked for.
        if (!isObject(p) || !file || /^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(file)) return [];
        return [{ url: photoUrl(body, file), caption: words(p.caption), source: source(p.source), license: str(p.license), credit: str(p.credit ?? p.attribution) }];
      }),
      missions: list(r.missions).flatMap((m) => (typeof m === 'string' ? [{ id: m, names: {} }] : isObject(m) && str(m.id) ? [{ id: str(m.id)!, names: words(m.names ?? m.name) }] : [])),
    };
  });

/* -------------------------------------------------------------- missions */

export interface Landing {
  id: string;
  names: Words;
  position: LngLat;
  /** ms. */
  date: number | null;
  operator: Words;
  /** Landed softly, crashed, on purpose or not, as the source has it. */
  kind: string | null;
  description: Words;
  source: Source | null;
  accuracy_m: number | null;
}
export interface RoverTrack {
  id: string;
  names: Words;
  line: LngLat[];
  length_m: number | null;
  from: number | null;
  to: number | null;
  source: Source | null;
  landing: string | null;
}
export const getMissions = (body: string, signal?: AbortSignal): Promise<{ landings: Landing[]; tracks: RoverTrack[] }> =>
  api<Record<string, unknown>>(`${path(body)}/missions`, { signal }).then((r) => ({
    landings: list(r.landings ?? r.sites).flatMap((x) =>
      isObject(x) && str(x.id) && isLngLat(x.position)
        ? [{ id: str(x.id)!, names: words(x.names ?? x.name), position: x.position, date: when(x.date), operator: words(x.operator ?? x.agency), kind: str(x.kind ?? x.outcome), description: words(x.description), source: source(x.source), accuracy_m: num(x.accuracy_m) }]
        : [],
    ),
    tracks: list(r.tracks ?? r.routes).flatMap((x) => {
      const line = isObject(x) ? list(x.line ?? x.points).filter(isLngLat) : [];
      return isObject(x) && str(x.id) && line.length > 1
        ? [{ id: str(x.id)!, names: words(x.names ?? x.name), line, length_m: num(x.length_m), from: when(x.from), to: when(x.to), source: source(x.source), landing: str(x.landing) }]
        : [];
    }),
  }));

/* ------------------------------------------------------------- ephemeris */

export interface Orbit {
  id: string;
  names: Words;
  track: Track;
  source: Source | null;
}
export interface Ephemeris {
  sun: Track | null;
  earth: Track | null;
  orbits: Orbit[];
  source: Source | null;
}
/** Columns of numbers at even steps from `start`, Unix seconds. One bad number would move all that follow it in time: then there is no table. */
function track(start: unknown, step: unknown, lon: unknown, lat: unknown, km: unknown): Track | null {
  const columns = [lon, lat].map(list);
  const good = (c: unknown[]): c is number[] => c.every((v) => num(v) !== null);
  if (num(start) === null || !num(step) || num(step)! <= 0 || columns[0]!.length < 4 || columns[0]!.length !== columns[1]!.length || !columns.every(good)) return null;
  const far = list(km);
  return { start: num(start)! * 1000, step: num(step)! * 1000, lon: columns[0] as number[], lat: columns[1] as number[], km: far.length === columns[0]!.length && good(far) ? far : null };
}
export const getEphemeris = (body: string, signal?: AbortSignal): Promise<Ephemeris> =>
  api<Record<string, unknown>>(`${path(body)}/ephemeris`, { signal }).then((r) => {
    const c = isObject(r.columns) ? r.columns : {};
    return {
      sun: track(r.start, r.step_s, c.sun_lon, c.sun_lat, c.sun_km),
      earth: track(r.start, r.step_s, c.earth_lon, c.earth_lat, c.earth_km),
      source: source(r.source),
      orbits: list(r.orbits).flatMap((o) => {
        if (!isObject(o) || !str(o.id)) return [];
        const k = isObject(o.columns) ? o.columns : o;
        const t = track(o.start, o.step_s, k.lon, k.lat, k.km ?? k.alt_km);
        return t ? [{ id: str(o.id)!, names: words(o.names ?? o.name), track: t, source: source(o.source) }] : [];
      }),
    };
  });
