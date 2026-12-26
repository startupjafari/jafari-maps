import type { Bounds, LngLat } from '@jafari/maps';
import { api, ApiError, getElevations } from '../../lib/api';
import { PER_REQUEST } from '../measure/heights';
import { type Done, type Job, work } from './land-jobs';
import type { Grid } from './land-math';

/** The largest side of a rectangle, metres; the server takes a little more. */
export const WIDEST = 104_000;
const MOST = 512;
const DEGREE = 111_195;

/** Metres of a window from west to east and from south to north. */
export const sidesOf = ([w, s, e, n]: Bounds): [number, number] => [(e - w) * DEGREE * Math.cos((Math.min(Math.abs(s), Math.abs(n)) * Math.PI) / 180), (n - s) * DEGREE];
export function boxOf(points: readonly LngLat[], margin: number): Bounds {
  let [w, s, e, n] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of points) [w, s, e, n] = [Math.min(w, x), Math.min(s, y), Math.max(e, x), Math.max(n, y)];
  const dy = margin / DEGREE;
  const dx = dy / Math.cos((Math.max(Math.abs(s), Math.abs(n)) * Math.PI) / 180);
  return [w - dx, s - dy, e + dx, n + dy];
}

interface Answer {
  heights: (number | null)[] | null;
  terrain_zoom: number | null;
  cover: string | null;
  cover_zoom: number | null;
}
export interface Ground {
  grid: Grid;
  /** `null`: the map of the server is too coarse to tell what lies there. */
  coverZoom: number | null;
  /** Metres between the cells of the grid. */
  cell: number;
}

const pause = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const id = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => (clearTimeout(id), reject(new DOMException('', 'AbortError'))), { once: true });
  });

/** Another weight or height is asked of the same ground. */
const kept: { key: string; ground: Promise<Ground | null> }[] = [];

/** `null`: no height is known there. */
export function groundOf(bbox: Bounds, step: number, cover: boolean, dataset: string, signal: AbortSignal): Promise<Ground | null> {
  const [width, height] = sidesOf(bbox);
  const cell = Math.max(step, width / MOST, height / MOST);
  const columns = Math.min(MOST, Math.max(4, Math.round(width / cell)));
  const rows = Math.min(MOST, Math.max(4, Math.round(height / cell)));
  const body = { bbox, columns, rows, cover };
  const key = `${dataset} ${JSON.stringify(body)}`;
  const known = kept.find((k) => k.key === key);
  if (known) return known.ground;
  const ask = async () => {
    for (let i = 0; ; i++) {
      try {
        const a = await api<Answer>(`/ground?dataset=${encodeURIComponent(dataset)}`, { method: 'POST', body, signal });
        if (!a.heights) return null;
        const grid: Grid = {
          bbox, columns, rows,
          heights: Float32Array.from(a.heights, (h) => (h === null ? NaN : h / 10)),
          cover: a.cover === null ? null : Uint8Array.from(a.cover, (c) => c.charCodeAt(0) - 48),
          detail: a.terrain_zoom === null ? 0 : 30 * 2 ** Math.max(0, 12 - a.terrain_zoom),
        };
        return { grid, coverZoom: a.cover_zoom, cell: Math.max(width / columns, height / rows) };
      } catch (e) {
        if (!(e instanceof ApiError) || ![429, 503].includes(e.status) || i > 3) throw e;
        await pause(Math.min(5, e.retryAfter ?? 1) * 1000, signal);
      }
    }
  };
  const ground = ask();
  kept.unshift({ key, ground });
  kept.length = Math.min(kept.length, 3);
  // A failure or a question nobody waits for is asked again.
  ground.catch(() => kept.splice(0, kept.length, ...kept.filter((k) => k.ground !== ground)));
  return ground;
}

export const compute = (grid: Grid, job: Job, signal: AbortSignal): Promise<Done> => aside(() => new Worker(new URL('./land-worker.ts', import.meta.url), { type: 'module' }), { grid, job }, () => work(grid, job), signal);

/** One answer of a worker, which ends with it or with the signal. `self`: the same without one. */
export function aside<T>(make: () => Worker, message: unknown, self: () => T, signal: AbortSignal): Promise<T> {
  return new Promise((resolve, reject) => {
    const worker = make();
    const end = (f: () => void) => (worker.terminate(), f());
    worker.onmessage = (e: MessageEvent<T>) => end(() => resolve(e.data));
    // A browser that refuses workers waits a little instead.
    worker.onerror = () => end(() => resolve(self()));
    if (signal.aborted) return end(() => reject(new DOMException('', 'AbortError')));
    signal.addEventListener('abort', () => end(() => reject(new DOMException('', 'AbortError'))), { once: true });
    worker.postMessage(message);
  });
}

export async function heightsAlong(points: LngLat[], dataset: string, signal: AbortSignal): Promise<(number | null)[]> {
  const parts: LngLat[][] = [];
  for (let i = 0; i < points.length; i += PER_REQUEST) parts.push(points.slice(i, i + PER_REQUEST));
  return (await Promise.all(parts.map((p) => getElevations(p, dataset, signal)))).flat();
}
