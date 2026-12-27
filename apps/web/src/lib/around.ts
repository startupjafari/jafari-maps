import type { Bounds, Language, LngLat } from '@jafari/maps';
import { api, ApiError, isAbort } from './api';

/** Objects of the map around a point, along a way or in an area, crates/maps-server/src/api/around.rs. */
export interface Around {
  id: string;
  dataset: string;
  layer: string;
  category: string | null;
  name: string | null;
  address: string | null;
  position: LngLat;
  bbox: Bounds | null;
  /** Metres in a straight line. */
  distance: number | null;
  /** Metres from the beginning of the way. */
  along: number | null;
  attrs: Record<string, string>;
  /** Only when the largest are asked for. */
  size: { area?: number; holes?: number; largest_hole?: number; length?: number } | null;
}
export interface Found {
  hits: Around[];
  /** Two letters of the countries each dataset is a map of. */
  countries: Record<string, string[]>;
  /** All of them, not only those that are listed. */
  total: number;
  by: Record<string, number>;
  /** Metres of all pieces of a line that is asked for by its whole name. */
  length: number | null;
}
export interface LayerOf {
  id: string;
  categories?: readonly string[];
}
export type Where = { at: LngLat; radius: number } | { line: readonly LngLat[]; radius: number } | { area: readonly LngLat[] } | { bbox: Bounds } | { unit: { id: string; at: LngLat } };
export interface AroundRequest {
  dataset: string;
  lang: Language;
  layers: readonly LayerOf[];
  where: Where;
  beside?: { layers: readonly LayerOf[]; radius: number };
  q?: string;
  exact?: boolean;
  order?: 'distance' | 'size';
  limit: number;
}
/** Longitudes past the 180th meridian come from a map that was turned round. */
const turned = ([lon, lat]: LngLat): LngLat => [((((lon + 180) % 360) + 360) % 360) - 180, lat];
const placed = (w: Where): Where =>
  'at' in w ? { ...w, at: turned(w.at) } : 'line' in w ? { ...w, line: w.line.map(turned) } : 'area' in w ? { area: w.area.map(turned) } : 'unit' in w ? { unit: { ...w.unit, at: turned(w.unit.at) } } : w;

/** The server prepares the objects of a country when they are asked for the first time. */
export async function getAround({ where, ...r }: AroundRequest, signal: AbortSignal, tries = 9): Promise<Found> {
  for (let i = 0; ; i++) {
    try {
      return await api<Found>('/around', { method: 'POST', body: { ...r, ...placed(where) }, signal });
    } catch (e) {
      if (isAbort(e) || !(e instanceof ApiError) || ![429, 503].includes(e.status) || i >= tries) throw e;
      await new Promise((ok) => setTimeout(ok, Math.min(3, e.retryAfter ?? 1) * 1000));
      signal.throwIfAborted();
    }
  }
}

/** So many points of a way as the server takes, the bends first (Douglas–Peucker). */
export function thinned(line: readonly LngLat[], most = 2000): LngLat[] {
  let tolerance = 0.0002;
  let out = [...line];
  while (out.length > most) {
    out = simplified(line, tolerance);
    tolerance *= 2;
  }
  return out;
}
function simplified(line: readonly LngLat[], tolerance: number): LngLat[] {
  const keep = new Uint8Array(line.length);
  keep[0] = keep[line.length - 1] = 1;
  const todo: [number, number][] = [[0, line.length - 1]];
  for (let part = todo.pop(); part; part = todo.pop()) {
    const [a, b] = part;
    const [ax, ay] = line[a]!;
    const k = Math.cos((ay * Math.PI) / 180);
    const [dx, dy] = [(line[b]![0] - ax) * k, line[b]![1] - ay];
    const long = dx * dx + dy * dy;
    let far = tolerance;
    let at = -1;
    for (let i = a + 1; i < b; i++) {
      const [x, y] = [(line[i]![0] - ax) * k, line[i]![1] - ay];
      const t = long ? Math.min(1, Math.max(0, (x * dx + y * dy) / long)) : 0;
      const d = Math.hypot(x - t * dx, y - t * dy);
      if (d > far) [far, at] = [d, i];
    }
    if (at < 0) continue;
    keep[at] = 1;
    todo.push([a, at], [at, b]);
  }
  return line.filter((_, i) => keep[i]);
}
