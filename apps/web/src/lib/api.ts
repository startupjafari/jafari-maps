import type { Bounds, DatasetInfo, Language, LngLat } from '@jafari/maps';
import { halves } from './geo';

export interface Hit {
  id: string;
  class: string;
  name: string;
  address: string | null;
  position: LngLat;
  bbox: Bounds | null;
  distance: number | null;
  score: number;
  /** The independent index that knows the place; absent for the main one. */
  source?: string | null;
}
export interface FeatureCard {
  /** Whose object it is, in the world of several countries. */
  dataset?: string;
  id: string;
  class: string;
  name: string | null;
  names: Record<string, string>;
  position: LngLat;
  bbox: Bounds | null;
  address: string | null;
  attrs: Record<string, string>;
  /** Square metres of its outline, metres of its line; a long river or street is several objects. */
  area?: number;
  length?: number;
}
export type Profile = 'car' | 'truck' | 'foot' | 'bicycle';
/** Metres and tonnes. What is missing is taken from a typical truck (docs/ROUTING.md). */
export interface Vehicle {
  height?: number;
  width?: number;
  length?: number;
  weight?: number;
  axle_load?: number;
  hazmat?: boolean;
}
export type Avoid = 'motorway' | 'unpaved' | 'ferry' | 'toll';
export interface Step {
  maneuver: 'depart' | 'arrive' | 'turn' | 'continue' | 'roundabout' | 'merge' | 'ramp' | 'uturn';
  modifier: string | null;
  exit: number | null;
  name: string;
  ref: string | null;
  distance: number;
  duration: number;
  position: LngLat;
  geometry_index: number;
  bearing_after: number;
  instruction: string;
}
/** Up to 200 samples along the way; a height is `null` where the model has no data. */
export interface ElevationProfile {
  distance: number[];
  height: (number | null)[];
  ascent: number;
  descent: number;
  min: number;
  max: number;
}
export interface Route {
  distance: number;
  duration: number;
  geometry: LngLat[];
  bbox: Bounds;
  legs: { distance: number; duration: number; steps: Step[] }[];
  /** `null` when the dataset has no terrain. */
  elevation?: ElevationProfile | null;
  /** The slope is part of `duration`. */
  relief?: boolean;
  /** Toll booths on the way; a server before 1.1 does not tell. */
  tolls?: LngLat[];
}
export interface RouteResponse {
  routes: Route[];
  waypoints: { position: LngLat; distance: number; name: string | null }[];
  /** Borders on the way, in the world of several countries. */
  crossings?: { position: LngLat; from: string; to: string; checkpoint: boolean; leg: number }[];
}
export interface RouteRequest {
  profile: Profile;
  points: LngLat[];
  alternatives: number;
  lang: Language;
  avoid: Avoid[];
  /** Only with the profile `truck`. */
  vehicle?: Vehicle;
  /** Rings of places that the way must not enter. */
  avoid_areas?: LngLat[][];
  /** Direction of movement: a new route does not begin with a turn back when there is a way on. */
  depart_bearing?: number;
}

export class ApiError extends Error {
  constructor(
    /** `offline` when the request never reached the server. */
    readonly code: string,
    readonly status: number,
    message: string,
    readonly retryAfter: number | null = null,
  ) {
    super(message);
  }
}

export const isAbort = (e: unknown) => e instanceof DOMException && e.name === 'AbortError';

interface Options {
  method?: string;
  /** A Blob goes as it is, anything else as JSON. */
  body?: unknown;
  signal?: AbortSignal;
}

let onUnauthorized: () => void = () => {};
export const setUnauthorizedHandler = (f: () => void) => {
  onUnauthorized = f;
};

export async function api<T>(path: string, { method = 'GET', body, signal }: Options = {}): Promise<T> {
  let res: Response;
  try {
    res = await fetch(`/api/v1${path}`, {
      method,
      signal,
      credentials: 'same-origin',
      headers: body === undefined ? undefined : { 'content-type': body instanceof Blob ? 'application/octet-stream' : 'application/json' },
      body: body === undefined ? undefined : body instanceof Blob ? body : JSON.stringify(body),
    });
  } catch (e) {
    if (isAbort(e)) throw e;
    throw new ApiError('offline', 0, 'network error');
  }
  const text = await res.text();
  const after = Number(res.headers.get('retry-after'));
  const wait = after > 0 ? after : null;
  let json: unknown;
  try {
    json = text ? JSON.parse(text) : undefined;
  } catch {
    // A proxy or a dead upstream answers with HTML.
    throw new ApiError(res.ok ? 'bad_response' : 'server', res.status, res.statusText, wait);
  }
  if (!res.ok) {
    const err = (json as { error?: { code?: string; message?: string } } | undefined)?.error;
    if (res.status === 401 && !path.startsWith('/auth/')) onUnauthorized();
    throw new ApiError(err?.code ?? 'server', res.status, err?.message ?? res.statusText, wait);
  }
  return json as T;
}

const query = (o: Record<string, string | number | undefined>) =>
  new URLSearchParams(Object.entries(o).flatMap(([k, v]) => (v === undefined ? [] : [[k, String(v)]]))).toString();

export const getDatasets = (signal?: AbortSignal) => api<DatasetInfo[]>('/datasets', { signal });

export interface SearchParams {
  q: string;
  lang: Language;
  near?: LngLat;
  bbox?: Bounds;
  limit?: number;
  dataset: string;
}
const partial = new WeakSet<Hit[]>();
/** Not every country of the world was asked in time. */
export const isPartial = (hits: Hit[]) => partial.has(hits);

/** An area over the 180th meridian is asked for in two parts. */
export async function search(p: SearchParams, signal?: AbortSignal): Promise<Hit[]> {
  const parts = p.bbox ? halves(p.bbox) : [undefined];
  const found = await Promise.all(parts.map((bbox) => searchIn({ ...p, bbox }, signal)));
  if (found.length === 1) return found[0]!;
  const ids = new Set<string>();
  const hits = found
    .flat()
    .filter((h) => !ids.has(h.id) && ids.add(h.id))
    .sort((a, b) => b.score - a.score)
    .slice(0, p.limit);
  if (found.some(isPartial)) partial.add(hits);
  return hits;
}

const searchIn = (p: SearchParams, signal?: AbortSignal) =>
  api<{ hits: Hit[]; partial?: boolean }>(
    `/search?${query({
      q: p.q,
      lang: p.lang,
      lat: p.near?.[1].toFixed(5),
      lon: p.near?.[0].toFixed(5),
      limit: p.limit,
      bbox: p.bbox?.map((v) => v.toFixed(5)).join(','),
      dataset: p.dataset,
    })}`,
    { signal },
  ).then((r) => {
    if (r.partial) partial.add(r.hits);
    return r.hits;
  });

export const reverse = (p: LngLat, lang: Language, dataset: string, limit: number, signal?: AbortSignal) =>
  api<{ hits: Hit[] }>(`/reverse?${query({ lat: p[1].toFixed(6), lon: p[0].toFixed(6), lang, limit, dataset })}`, { signal }).then(
    (r) => r.hits,
  );

const SETTLEMENTS = new Set(['city', 'town', 'village', 'hamlet']);
/** At any distance. A server before 1.0 does not know the question and answers with what is around. */
export const nearestSettlement = (p: LngLat, lang: Language, dataset: string, signal?: AbortSignal) =>
  api<{ hits: Hit[] }>(`/reverse?${query({ lat: p[1].toFixed(6), lon: p[0].toFixed(6), lang, limit: 1, dataset, kind: 'settlement' })}`, { signal }).then(
    (r) => r.hits.find((h) => SETTLEMENTS.has(h.class) && h.distance !== null) ?? null,
  );

/** `near`: where the object was seen; in the world of many countries it tells which to ask. */
export const getFeature = (dataset: string, id: string, lang: Language, near?: LngLat, signal?: AbortSignal) =>
  api<FeatureCard>(`/features/${encodeURIComponent(dataset)}/${encodeURIComponent(id)}?${query({ lang, lat: near?.[1].toFixed(5), lon: near?.[0].toFixed(5) })}`, { signal });

export const getElevations = (points: LngLat[], dataset: string, signal?: AbortSignal) =>
  api<{ heights: (number | null)[] }>(`/elevation?${query({ dataset })}`, { method: 'POST', body: { points }, signal }).then((r) => r.heights);

/** A long way that was not ready in time is asked for again: by then the server has read its roads from the disk, and it takes a second. */
export const getRoute = (r: RouteRequest, dataset: string, signal?: AbortSignal) => {
  const ask = () => api<RouteResponse>(`/route?${query({ dataset })}`, { method: 'POST', body: r, signal });
  const again = (e: unknown) => (e instanceof ApiError && e.code === 'timeout' && !signal?.aborted ? ask() : Promise.reject(e));
  return ask().catch(again).catch(again);
};
