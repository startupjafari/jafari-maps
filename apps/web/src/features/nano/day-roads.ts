import type { Language, LngLat } from '@jafari/maps';
import { api, ApiError, getRoute, type Profile } from '../../lib/api';
import { MAX_POINTS } from '../../lib/nav';
import type { Trip, Visits } from './day-order';
import { EXACT, planVisits } from './day-order';
import type { Leg } from './day-plan';

/** As many as the server takes, routing::MAX_PLACES. */
export const MOST = 30;
interface Matrix {
  durations: (number | null)[][];
  distances: (number | null)[][];
  /** `distance`: from the point to its road, m; `null`: there is no road near. */
  waypoints: ({ position: LngLat; distance: number; name: string | null } | null)[];
}
/** Pairs in one question: an answer over half a continent must come before the server gives up. */
const PAIRS = 150;
const AT_ONCE = 3;

const pause = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const id = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => (clearTimeout(id), reject(new DOMException('', 'AbortError'))), { once: true });
  });

/** The time from each point to each other one, or only from the first `from` of them. */
export async function matrixOf(points: readonly LngLat[], profile: Profile, lang: Language, dataset: string, signal: AbortSignal, from = points.length): Promise<Matrix> {
  const out: Matrix = { durations: [], distances: [], waypoints: [] };
  const long = Math.max(1, Math.floor(PAIRS / points.length));
  const parts: number[][] = [];
  for (let i = 0; i < from; i += long) parts.push(points.slice(i, Math.min(from, i + long)).map((_, k) => i + k));
  const ask = async (sources: number[], tries = 0): Promise<void> => {
    try {
      const m = await api<Matrix>(`/matrix?dataset=${encodeURIComponent(dataset)}`, { method: 'POST', body: { profile, points, sources, lang }, signal });
      sources.forEach((s, i) => ([out.durations[s], out.distances[s]] = [m.durations[i]!, m.distances[i]!]));
      out.waypoints = m.waypoints;
    } catch (e) {
      if (!(e instanceof ApiError) || ![429, 503, 504].includes(e.status) || tries > 3) throw e;
      await pause(Math.min(5, e.retryAfter ?? 1) * 1000, signal);
      // Too much at once is less by halves.
      const half = Math.ceil(sources.length / 2);
      await ask(sources.slice(0, half), tries + 1);
      if (half < sources.length) await ask(sources.slice(half), tries + 1);
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, async () => {
    for (let p = parts.shift(); p; p = parts.shift()) await ask(p);
  }));
  return out;
}

/** The best order; aside from the page when it takes longer than a frame or two. */
export function order(trip: Trip, signal: AbortSignal): Promise<Visits> {
  if (trip.times.length <= EXACT + 1) return Promise.resolve(planVisits(trip));
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL('./day-worker.ts', import.meta.url), { type: 'module' });
    const end = (f: () => void) => (worker.terminate(), f());
    worker.onmessage = (e: MessageEvent<Visits>) => end(() => resolve(e.data));
    // A browser that refuses workers waits a little instead.
    worker.onerror = () => end(() => resolve(planVisits(trip)));
    signal.addEventListener('abort', () => end(() => reject(new DOMException('', 'AbortError'))), { once: true });
    worker.postMessage(trip);
  });
}

/** The way itself through the points in their order. */
export async function wayOf(points: readonly LngLat[], profile: Profile, lang: Language, dataset: string, signal: AbortSignal): Promise<{ legs: Leg[]; line: LngLat[] }> {
  const parts: LngLat[][] = [];
  for (let i = 0; i < points.length - 1; i += MAX_POINTS - 1) parts.push(points.slice(i, i + MAX_POINTS));
  const routes = await Promise.all(parts.map((p) => getRoute({ profile, points: p, alternatives: 0, lang, avoid: [] }, dataset, signal).then((r) => r.routes[0]!)));
  return { legs: routes.flatMap((r) => r.legs.map(({ distance, duration }) => ({ distance, duration }))), line: routes.flatMap((r) => r.geometry) };
}
