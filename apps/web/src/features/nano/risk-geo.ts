import type { LngLat } from '@jafari/maps';
import { away, bearing } from './mine-geo';

/* Where smoke goes and what water covers: plain counting, without the network and without words. */

export const ring = (at: LngLat, km: number, n = 48): LngLat[] => Array.from({ length: n + 1 }, (_, i) => away(at, km, ((i % n) * 360) / n));

// ------------------------------------------------------------------- smoke --
export interface Wind {
  at: number;
  /** m/s, and where it blows from, degrees. */
  speed: number;
  from: number;
}
export interface Drift {
  at: number;
  position: LngLat;
  /** From the fire, km and degrees. */
  km: number;
  to: number;
  speed: number;
}
/** Below this a direction means nothing: the air stands, m/s. */
export const STILL = 1;
/** To each side of the way: a forecast of the direction errs so much, and smoke spreads. */
export const SPREAD = 20;
/** The wind between two hours of the model: by its parts, so that 350° and 10° make north. */
export function windAt(list: readonly Wind[], at: number): Wind | null {
  const i = list.findIndex((w) => w.at >= at);
  if (i < 0) return null;
  const [a, b] = [list[Math.max(0, i - 1)]!, list[i]!];
  const k = b.at === a.at ? 1 : Math.min(1, Math.max(0, (at - a.at) / (b.at - a.at)));
  const part = (w: Wind) => [Math.sin((w.from * Math.PI) / 180) * w.speed, Math.cos((w.from * Math.PI) / 180) * w.speed] as const;
  const [p, q] = [part(a), part(b)];
  const [x, y] = [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k];
  return { at, speed: Math.hypot(x, y), from: ((Math.atan2(x, y) * 180) / Math.PI + 360) % 360 };
}
const HOUR = 3_600_000;
/** Hour by hour with the wind of the forecast. `source`: from where it is measured when the way goes on. */
export function drift(from: LngLat, start: number, hours: number, wind: (at: number) => Wind | null, source = from): Drift[] {
  const out: Drift[] = [];
  let p = from;
  for (let i = 0; i < hours; i++) {
    const w = wind(start + (i + 0.5) * HOUR);
    if (!w) break;
    p = away(p, w.speed * 3.6, w.from + 180);
    const [km, to] = [far(source, p), bearing(source, p)];
    out.push({ at: start + (i + 1) * HOUR, position: p, km, to, speed: w.speed });
  }
  return out;
}
export const far = ([a, b]: LngLat, [c, d]: LngLat) => {
  const r = Math.PI / 180;
  const h = Math.sin(((d - b) * r) / 2) ** 2 + Math.cos(b * r) * Math.cos(d * r) * Math.sin(((c - a) * r) / 2) ** 2;
  return 12742 * Math.asin(Math.sqrt(h));
};
/** The area it may come to: wider and wider along the way. The outer edge only: a way that turns would cross a shape made of its two sides. */
export function plume(from: LngLat, way: readonly Drift[]): LngLat[] {
  const all: LngLat[] = [from];
  let wide = 0;
  way.forEach((d, i) => {
    const step = far(way[i - 1]?.position ?? from, d.position);
    // As wide as the error has grown along the way itself, not along the straight line.
    wide += step * Math.tan((SPREAD * Math.PI) / 180);
    all.push(...ring(d.position, wide, 24));
  });
  return hull(all);
}
/** The convex edge around points, closed. None of them lies across the 180th meridian from another. */
export function hull(points: readonly LngLat[]): LngLat[] {
  const list = [...points].sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  if (list.length < 3) return [];
  const turn = (o: LngLat, a: LngLat, b: LngLat) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const half = (all: readonly LngLat[]) => {
    const out: LngLat[] = [];
    for (const p of all) {
      while (out.length > 1 && turn(out.at(-2)!, out.at(-1)!, p) <= 0) out.pop();
      out.push(p);
    }
    return out.slice(0, -1);
  };
  const edge = [...half(list), ...half([...list].reverse())];
  return [...edge, edge[0]!];
}

// ------------------------------------------------------------------- water --
export interface Ground {
  /** Cells in a row, and rows, from the north-west. */
  w: number;
  h: number;
  /** Metres; `null`: not known. */
  heights: readonly (number | null)[];
  /** Where there is water now. */
  water: readonly boolean[];
}
/**
 * What lies under water that has risen by `rise` metres. Water spreads from where it is to neighbours that lie no higher than its new
 * surface; a hollow behind higher ground stays dry. Each cell takes the surface of the water that is nearest along the way: a river falls.
 */
export function flood(g: Ground, rise: number): { depth: (number | null)[]; cells: number } {
  const depth: (number | null)[] = g.heights.map(() => null);
  const level = new Float64Array(g.w * g.h);
  const seen = new Uint8Array(g.w * g.h);
  const around = (i: number) => {
    const [x, y] = [i % g.w, Math.floor(i / g.w)];
    return [x > 0 && i - 1, x < g.w - 1 && i + 1, y > 0 && i - g.w, y < g.h - 1 && i + g.w].filter((v): v is number => v !== false);
  };
  const surface = surfaceOf(g);
  let front: number[] = [];
  g.water.forEach((wet, i) => {
    if (!wet || g.heights[i] === null) return;
    level[i] = Math.min(g.heights[i]!, surface[i]!) + rise;
    seen[i] = 1;
    front.push(i);
  });
  let cells = 0;
  while (front.length) {
    const next: number[] = [];
    for (const i of front)
      for (const n of around(i)) {
        const height = g.heights[n];
        if (seen[n] || height == null || height > level[i]!) continue;
        seen[n] = 1;
        level[n] = level[i]!;
        depth[n] = level[i]! - height;
        cells++;
        next.push(n);
      }
    front = next;
  }
  return { depth, cells };
}
/**
 * How high the water stands at each of its cells. The model of the relief has banks, trees and bridges over the water in it, and errs by a metre
 * or two: the lower quarter of the water around is taken for its surface.
 */
function surfaceOf({ w, h, heights, water }: Ground, around = 4): Float64Array {
  const out = new Float64Array(w * h);
  water.forEach((wet, i) => {
    if (!wet) return;
    const [x, y] = [i % w, Math.floor(i / w)];
    const list: number[] = [];
    for (let v = Math.max(0, y - around); v <= Math.min(h - 1, y + around); v++)
      for (let u = Math.max(0, x - around); u <= Math.min(w - 1, x + around); u++) {
        const n = v * w + u;
        if (water[n] && heights[n] != null) list.push(heights[n]!);
      }
    list.sort((a, b) => a - b);
    out[i] = list[Math.floor(list.length / 4)] ?? 0;
  });
  return out;
}
/** Without ponds: what rises is a river, a lake or a sea, so only water that is large or goes on beyond the edge. */
export function largeWater({ w, h, water }: Pick<Ground, 'w' | 'h' | 'water'>, least = 40): boolean[] {
  const out = water.map(() => false);
  const seen = new Uint8Array(w * h);
  water.forEach((wet, start) => {
    if (!wet || seen[start]) return;
    const part = [start];
    let edge = false;
    seen[start] = 1;
    for (let k = 0; k < part.length; k++) {
      const [x, y] = [part[k]! % w, Math.floor(part[k]! / w)];
      edge ||= x === 0 || y === 0 || x === w - 1 || y === h - 1;
      // A river may go from corner to corner of the cells.
      for (let j = Math.max(0, y - 1); j <= Math.min(h - 1, y + 1); j++)
        for (let i = Math.max(0, x - 1); i <= Math.min(w - 1, x + 1); i++) {
          const n = j * w + i;
          if (water[n] && !seen[n]) part.push(n), (seen[n] = 1);
        }
    }
    if (edge || part.length >= least) for (const i of part) out[i] = true;
  });
  return out;
}
/** Neighbours of a row become one rectangle: thousands of squares are too many for a layer. */
export function strips(g: Pick<Ground, 'w' | 'h'>, take: (i: number) => boolean): { y: number; from: number; to: number }[] {
  const out: { y: number; from: number; to: number }[] = [];
  for (let y = 0; y < g.h; y++)
    for (let x = 0; x < g.w; x++) {
      if (!take(y * g.w + x)) continue;
      const from = x;
      while (x < g.w && take(y * g.w + x)) x++;
      out.push({ y, from, to: x });
    }
  return out;
}
