import type { LngLat } from '@jafari/maps';

/** Places over the ground at even steps of time. */
export interface Track {
  /** ms. */
  from: number;
  step: number;
  points: readonly LngLat[];
  /** Beside every point: how far or how high, metres. */
  far: readonly number[] | null;
}

const rad = Math.PI / 180;
const vector = ([lon, lat]: LngLat) => [Math.cos(lat * rad) * Math.cos(lon * rad), Math.cos(lat * rad) * Math.sin(lon * rad), Math.sin(lat * rad)] as const;

export const until = (t: Track) => t.from + (t.points.length - 1) * t.step;

/** Where it stands at the moment; `null` where the table says nothing: it is never continued by guess. */
export function placeAt(t: Track, at: number): { position: LngLat; far: number | null } | null {
  const x = (at - t.from) / t.step;
  if (!t.points.length || !(x >= 0) || x > t.points.length - 1) return null;
  const i = Math.min(Math.floor(x), Math.max(0, t.points.length - 2));
  const k = x - i;
  const [a, b] = [t.points[i]!, t.points[i + 1] ?? t.points[i]!];
  const [p, q] = [vector(a), vector(b)];
  const [u, v, w] = [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k, p[2] + (q[2] - p[2]) * k];
  const [f, g] = [t.far?.[i], t.far?.[i + 1] ?? t.far?.[i]];
  return { position: [Math.atan2(v, u) / rad, Math.atan2(w, Math.hypot(u, v)) / rad], far: f === undefined || g === undefined ? null : f + (g - f) * k };
}
