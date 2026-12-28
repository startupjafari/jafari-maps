import type { Bounds, DatasetInfo, Language, LngLat } from './types.js';

/** An answer of the search or of the reverse search. */
export interface SearchHit {
  /** `n|w|r|o` + number; `o0` for a typed coordinate. */
  id: string;
  /** Class name from the GeoFormat schema, for example `cafe`; `coordinate` for a typed coordinate. */
  class: string;
  name: string;
  address: string | null;
  position: LngLat;
  bbox: Bounds | null;
  /** Metres from the point of the query, if it had one. */
  distance: number | null;
  score: number;
  /** Id of the source when the hit is not from the main data. */
  source?: string;
  /** Id of the country's dataset, only in answers of the dataset `world`. */
  dataset?: string;
}

export interface FeatureCard {
  id: string;
  /** Id of the country's dataset, only in answers of the dataset `world`. */
  dataset?: string;
  class: string;
  name: string | null;
  names: Record<string, string>;
  position: LngLat;
  bbox: Bounds | null;
  address: string | null;
  attrs: Record<string, string>;
}

export type RouteProfile = 'car' | 'foot' | 'bicycle' | 'truck';
export type RouteAvoid = 'motorway' | 'unpaved' | 'ferry';

/** Size of a lorry. What is left out is taken from the typical lorry of the server. */
export interface Vehicle {
  /** Metres. */
  height?: number;
  width?: number;
  length?: number;
  /** Tonnes. */
  weight?: number;
  axle_load?: number;
  hazmat?: boolean;
}

export interface RouteRequest {
  profile: RouteProfile;
  /** 2 to 25 points. */
  points: LngLat[];
  /** How many other ways are welcome; only between two points. */
  alternatives?: number;
  lang?: Language;
  avoid?: RouteAvoid[];
  /** Direction of travel at the first point, degrees clockwise from north. */
  depart_bearing?: number | null;
  /** Only with `profile: 'truck'`. */
  vehicle?: Vehicle;
}

export interface RouteStep {
  maneuver: 'depart' | 'arrive' | 'turn' | 'continue' | 'roundabout' | 'merge' | 'ramp' | 'uturn';
  modifier: 'left' | 'right' | 'slight_left' | 'slight_right' | 'sharp_left' | 'sharp_right' | 'straight' | null;
  exit: number | null;
  name: string;
  ref: string | null;
  /** Metres. */
  distance: number;
  /** Seconds. */
  duration: number;
  position: LngLat;
  /** Index of the point in `geometry` of the route. */
  geometry_index: number;
  bearing_after: number;
  instruction: string;
}

export interface RouteElevation {
  /** Metres from the start, and the height there; `null` where it is not known. */
  distance: number[];
  height: (number | null)[];
  ascent: number;
  descent: number;
  min: number;
  max: number;
}

export interface Route {
  /** Metres. */
  distance: number;
  /** Seconds, from speed limits and kinds of roads: the data has no traffic. */
  duration: number;
  geometry: LngLat[];
  bbox: Bounds;
  legs: { distance: number; duration: number; steps: RouteStep[] }[];
  /** `null` when the dataset has no heights along the way. */
  elevation?: RouteElevation | null;
  /** The slope is part of `duration`. */
  relief?: boolean;
}

export interface RouteResponse {
  routes: Route[];
  /** `distance` is how far the road is from the point asked for, metres. */
  waypoints: { position: LngLat; distance: number; name: string | null }[];
  /** Borders on the way, only in the dataset `world`. Whether a checkpoint is open is not known. */
  crossings?: BorderCrossing[];
}

export interface BorderCrossing {
  position: LngLat;
  /** Ids of datasets. */
  from: string;
  to: string;
  /** Whether a checkpoint is mapped on this road. */
  checkpoint: boolean;
  leg: number;
}

export interface ClientOptions {
  /** Origin of Jafari Maps Server; `''` for the origin of the page. The client talks to nobody else. */
  baseUrl: string;
  /** `jmk_…`; without it a browser sends its session cookie to the same origin. */
  apiKey?: string;
  /** Milliseconds, default 30 000; 0 waits for ever. */
  timeout?: number;
  /** Replaces the global `fetch`, for example in tests. */
  fetch?: typeof fetch;
}

export interface RequestOptions {
  /** Cancels the request; the promise rejects with the reason of the signal. */
  signal?: AbortSignal;
}

export interface SearchParams {
  q: string;
  /** Default `ru`. */
  lang?: Language;
  /** Places near this point come first. */
  near?: LngLat;
  /** Only hits inside. */
  bbox?: Bounds;
  /** 1 to 200, default 10. */
  limit?: number;
  dataset?: string;
}

export interface ReverseParams {
  at: LngLat;
  lang?: Language;
  /** 1 to 20, default 1. */
  limit?: number;
  dataset?: string;
}

export interface MapsClient {
  datasets(o?: RequestOptions): Promise<DatasetInfo[]>;
  /** Also fit for suggestions while typing: cancel the request before the last one with `signal`. */
  search(p: SearchParams, o?: RequestOptions): Promise<SearchHit[]>;
  reverse(p: ReverseParams, o?: RequestOptions): Promise<SearchHit[]>;
  /** `near`: where the object was seen; in the dataset `world` it tells the country. */
  feature(p: { dataset: string; id: string; lang?: Language; near?: LngLat }, o?: RequestOptions): Promise<FeatureCard>;
  route(p: RouteRequest & { dataset?: string }, o?: RequestOptions): Promise<RouteResponse>;
  /** Metres above sea level for 1 to 512 points, in their order; `null` where the height is not known. */
  elevation(p: { points: LngLat[]; dataset?: string }, o?: RequestOptions): Promise<(number | null)[]>;
}

/** The server refused, answered nonsense or could not be reached. Cancelling is not a `MapsApiError`. */
export class MapsApiError extends Error {
  override readonly name = 'MapsApiError';
  constructor(
    /** A code of the server (`docs/API.md`), or `network`, `timeout`, `bad_response`. */
    readonly code: string,
    message: string,
    /** HTTP status; 0 when there was no answer. */
    readonly status = 0,
    /** Seconds to wait before the next attempt, if the server said so. */
    readonly retryAfter: number | null = null,
    /** Names the request in the journal of the server. */
    readonly requestId: string | null = null,
    options?: ErrorOptions,
  ) {
    super(message, options);
  }
}

type Query = Record<string, string | number | undefined>;

/** Calls the HTTP API of Jafari Maps Server. Needs only `fetch`: works in browsers, workers and Node. */
export function createClient(options: ClientOptions): MapsClient {
  const api = `${options.baseUrl.replace(/\/+$/, '')}/api/v1`;
  const send = options.fetch ?? ((...a: Parameters<typeof fetch>) => fetch(...a));
  const patience = options.timeout ?? 30_000;

  async function call<T>(path: string, query: Query, o: RequestOptions | undefined, body?: unknown): Promise<T> {
    const signal = o?.signal;
    signal?.throwIfAborted();
    // Not AbortSignal.any: Safari has it only since 17.4.
    const stop = new AbortController();
    const cancel = () => stop.abort(signal?.reason);
    signal?.addEventListener('abort', cancel, { once: true });
    let late = false;
    const timer = patience > 0 ? setTimeout(() => ((late = true), stop.abort()), patience) : undefined;

    const params = new URLSearchParams();
    for (const [k, v] of Object.entries(query)) if (v !== undefined) params.set(k, String(v));
    const url = `${api}${path}${params.size ? `?${params}` : ''}`;
    const headers: Record<string, string> = { accept: 'application/json' };
    if (options.apiKey) headers.authorization = `Bearer ${options.apiKey}`;
    if (body !== undefined) headers['content-type'] = 'application/json';
    try {
      const res = await send(url, {
        method: body === undefined ? 'GET' : 'POST',
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: stop.signal,
      });
      return read(res, await res.text()) as T;
    } catch (e) {
      if (e instanceof MapsApiError) throw e;
      if (signal?.aborted) throw signal.reason;
      if (late) throw new MapsApiError('timeout', `No answer in ${patience} ms`);
      throw new MapsApiError('network', 'The server cannot be reached', 0, null, null, { cause: e });
    } finally {
      clearTimeout(timer);
      signal?.removeEventListener('abort', cancel);
    }
  }

  const hits = (r: { hits: SearchHit[] }) => r.hits;
  return {
    datasets: (o) => call('/datasets', {}, o),
    search: ({ q, lang, near, bbox, limit, dataset }, o) =>
      call<{ hits: SearchHit[] }>('/search', { q, lang, lon: near?.[0], lat: near?.[1], bbox: bbox?.join(','), limit, dataset }, o).then(hits),
    reverse: ({ at, lang, limit, dataset }, o) =>
      call<{ hits: SearchHit[] }>('/reverse', { lon: at[0], lat: at[1], lang, limit, dataset }, o).then(hits),
    feature: ({ dataset, id, lang, near }, o) =>
      call(`/features/${encodeURIComponent(dataset)}/${encodeURIComponent(id)}`, { lang, lon: near?.[0], lat: near?.[1] }, o),
    route: ({ dataset, ...request }, o) => call('/route', { dataset }, o, request),
    elevation: ({ points, dataset }, o) =>
      call<{ heights: (number | null)[] }>('/elevation', { dataset }, o, { points }).then((r) => r.heights),
  };
}

function read(res: Response, text: string): unknown {
  const id = res.headers.get('x-request-id');
  const wait = Number(res.headers.get('retry-after') ?? NaN);
  const retry = Number.isFinite(wait) ? wait : null;
  let json: unknown;
  try {
    json = JSON.parse(text);
  } catch {
    // A proxy or another server: they answer with pages.
    throw new MapsApiError('bad_response', `The answer is not JSON (HTTP ${res.status})`, res.status, retry, id);
  }
  if (res.ok) return json;
  const e = (json as { error?: { code?: unknown; message?: unknown } } | null)?.error;
  if (typeof e?.code !== 'string') throw new MapsApiError('bad_response', `HTTP ${res.status}`, res.status, retry, id);
  throw new MapsApiError(e.code, typeof e.message === 'string' ? e.message : e.code, res.status, retry, id);
}
