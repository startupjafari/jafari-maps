import type { Language, LngLat } from '@jafari/maps';
import { api, ApiError, type ElevationProfile } from '../../lib/api';
import { isLngLat, isObject } from '../../lib/storage';
import type { Orbit as Way, Track } from './ephemeris';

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
export const photoUrl = (body: string, file: string) => `/api/v1${path(body)}/photos/${encodeURIComponent(file)}`;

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
  /** What the number is of: the mean over the disc of a crater, or the value in the middle. */
  over: 'disc' | 'centre' | null;
  /** How wide a piece of ground the instrument sees at once, metres. */
  footprint_m: number | null;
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
const sure = (v: unknown) => SURE.find((c) => c === v) ?? null;
function fact(v: unknown): BodyFact | null {
  if (!isObject(v)) return null;
  const value = v.value;
  if (!(typeof value === 'number' ? Number.isFinite(value) : typeof value === 'string' ? value : isObject(value))) return null;
  return { value: value as BodyFact['value'], unit: str(v.unit), source: source(v.source), confidence: sure(v.confidence), over: v.over === 'disc' || v.over === 'centre' ? v.over : null, footprint_m: num(v.footprint_m) };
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
        const file = isObject(p) ? str(p.file) : null;
        if (!isObject(p) || !file) return [];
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
  /** ms, of the landing or the impact. */
  date: number | null;
  operator: string | null;
  kind: Words;
  /** Whose name stays on the map where two do not fit: 0 people were there, 1 came down whole, 2 the rest, 3 parts and craft that had ended their work. */
  rank: number;
  outcome: Words;
  note: Words;
  accuracy_m: number | null;
  confidence: Confidence | null;
  /** Whose the place is, and how it was found. */
  source: Source | null;
  method: string | null;
  /** Whose the other facts are. */
  facts: Source[];
  /** What stands beside it. */
  things: { id: string; names: Words; position: LngLat }[];
}
export interface RoverTrack {
  id: string;
  mission: string;
  kind: Words;
  /** Number of the walk or the drive. */
  eva: number | null;
  lines: LngLat[][];
  drawn_m: number | null;
  accuracy_m: number | null;
  confidence: Confidence | null;
  source: Source | null;
  method: Words;
  note: Words;
}
/** A rover whose way nobody has published as data. */
export interface Untracked {
  id: string;
  names: Words;
  reason: Words;
  start: LngLat | null;
}
/** A landing that no open source gives a trustworthy place of. */
export interface Unplaced {
  id: string;
  names: Words;
  date: number | null;
  reason: Words;
}
export interface Missions {
  landings: Landing[];
  tracks: RoverTrack[];
  untracked: Untracked[];
  unplaced: Unplaced[];
}
const WHOLE = new Set(['landed', 'sample_return', 'tilted', 'damaged']);
const rankOf = (x: Record<string, unknown>) => (x.crewed === true && x.kind === 'lander' ? 0 : WHOLE.has(String(x.outcome)) ? 1 : ['stage', 'orbiter'].includes(String(x.kind)) ? 3 : 2);
export const getMissions = (body: string, signal?: AbortSignal): Promise<Missions> =>
  api<Record<string, unknown>>(`${path(body)}/missions`, { signal }).then((r) => {
    const all = isObject(r.sources) ? r.sources : {};
    /** The file names a source by its id and tells about it once. */
    const from = (v: unknown): Source | null => {
      const id = typeof v === 'string' ? v : isObject(v) ? str(v.id) : null;
      if (!id) return null;
      const known = all[id];
      return { ...(isObject(known) ? known : {}), ...(isObject(v) && str(v.url) ? { url: str(v.url)! } : {}), id };
    };
    const label = (group: string, v: unknown): Words => {
      const g = isObject(r.labels) ? r.labels[group] : null;
      return isObject(g) && str(v) ? words(g[str(v)!] ?? v) : {};
    };
    const things = (v: unknown) => list(v).flatMap((o) => (isObject(o) && str(o.id) && isLngLat(o.position) ? [{ id: str(o.id)!, names: words(o.names), position: o.position }] : []));
    return {
      landings: list(r.sites).flatMap((x) => {
        if (!isObject(x) || !str(x.id) || !isLngLat(x.position)) return [];
        const place = isObject(x.position_source) ? x.position_source : {};
        return [{
          id: str(x.id)!, names: words(x.names), position: x.position, date: x.date ? when(x.date) : null, operator: str(x.operator), kind: label('kind', x.kind), rank: rankOf(x), outcome: label('outcome', x.outcome), note: words(x.note),
          accuracy_m: num(x.uncertainty_m), confidence: sure(x.confidence), source: from(place), method: str(place.method), facts: list(x.facts).map(from).filter((f) => f !== null), things: things(x.objects),
        }];
      }),
      tracks: list(r.tracks).flatMap((x) => {
        const lines = isObject(x) ? list(x.lines).map((l) => list(l).filter(isLngLat)).filter((l) => l.length > 1) : [];
        if (!isObject(x) || !str(x.id) || !lines.length) return [];
        return [{
          // Apollo 17 is a landing and the way from it by the same id: a press on one must not open the other.
          id: `track/${str(x.id)}`, mission: str(x.mission) ?? str(x.id)!, kind: label('track', x.kind), eva: num(x.eva), lines, drawn_m: num(x.drawn_length_m), accuracy_m: num(x.uncertainty_m), confidence: sure(x.confidence), source: from(x.source),
          method: words(x.method), note: words(x.note),
        }];
      }),
      untracked: list(r.missing_tracks).flatMap((x) => (isObject(x) && str(x.id) ? [{ id: str(x.id)!, names: words(x.names), reason: words(x.reason), start: isLngLat(x.start) ? x.start : null }] : [])),
      unplaced: list(r.missing_sites).flatMap((x) => (isObject(x) && str(x.id) ? [{ id: str(x.id)!, names: words(x.names), date: x.date ? when(x.date) : null, reason: words(x.reason) }] : [])),
    };
  });

/* ------------------------------------------------------------- ephemeris */

export interface Orbit {
  id: string;
  names: Words;
  way: Way;
  /** ms; places after it were predicted. */
  tracked: number | null;
  source: Source | null;
}
export interface Ephemeris {
  sun: Track | null;
  earth: Track | null;
  orbits: Orbit[];
  source: Source | null;
}
/** Columns of numbers at even steps from `start`, Unix seconds. One bad number would move all that follow it in time: then there is no table. */
function columns(start: unknown, step: unknown, all: unknown[]): { start: number; step: number; columns: number[][] } | null {
  const c = all.map(list);
  const n = c[0]?.length ?? 0;
  if (num(start) === null || !((num(step) ?? 0) > 0) || n < 4 || !c.every((y) => y.length === n && y.every((v) => num(v) !== null))) return null;
  return { start: num(start)! * 1000, step: num(step)! * 1000, columns: c as number[][] };
}
export const getEphemeris = (body: string, signal?: AbortSignal): Promise<Ephemeris> =>
  api<Record<string, unknown>>(`${path(body)}/ephemeris`, { signal }).then((r) => {
    const c = isObject(r.columns) ? r.columns : {};
    const track = (of: string): Track | null => {
      const t = columns(r.start, r.step_s, [c[`${of}_lon`], c[`${of}_lat`], c[`${of}_km`]]);
      return t && { start: t.start, step: t.step, lon: t.columns[0]!, lat: t.columns[1]!, km: t.columns[2]! };
    };
    return {
      sun: track('sun'),
      earth: track('earth'),
      source: source(r.source),
      orbits: list(r.orbits).flatMap((o) => {
        const t = isObject(o) && str(o.id) ? columns(o.start, o.step_s, [o.x_km, o.y_km, o.z_km]) : null;
        return t && isObject(o) ? [{ id: str(o.id)!, names: words(o.names), way: { start: t.start, step: t.step, xyz: t.columns }, tracked: o.tracked_until ? when(o.tracked_until) : null, source: source(o.source) }] : [];
      }),
    };
  });
