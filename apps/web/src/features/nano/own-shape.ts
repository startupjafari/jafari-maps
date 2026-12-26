import type { LngLat } from '@jafari/maps';
import type { Geometry } from '../../lib/geofiles';

/** A point that stands for a line or an area: the middle of the way, or a place that is certainly inside. */
export function middleOf(g: Geometry): LngLat | null {
  if (g.type === 'Point') return g.coordinates;
  if (g.type === 'LineString') {
    const l = g.coordinates;
    const long = l.map((p, i) => (i ? Math.hypot((p[0] - l[i - 1]![0]) * Math.cos((p[1] * Math.PI) / 180), p[1] - l[i - 1]![1]) : 0));
    let left = long.reduce((a, b) => a + b, 0) / 2;
    for (let i = 1; i < l.length; i++) {
      if (long[i]! >= left) {
        const k = long[i] ? left / long[i]! : 0;
        return [l[i - 1]![0] + (l[i]![0] - l[i - 1]![0]) * k, l[i - 1]![1] + (l[i]![1] - l[i - 1]![1]) * k];
      }
      left -= long[i]!;
    }
    return l[0] ?? null;
  }
  const ring = g.coordinates[0];
  if (!ring?.length) return null;
  const ys = ring.map((p) => p[1]);
  const [low, high] = [Math.min(...bounded(ys)), Math.max(...bounded(ys))];
  // Along the middle parallel the widest part that is inside, holes left out.
  let best: { at: LngLat; wide: number } | null = null;
  for (const part of [0.5, 0.38, 0.62, 0.25, 0.75]) {
    const y = low + (high - low) * part;
    const cuts: number[] = [];
    for (const r of g.coordinates)
      for (let i = 0, j = r.length - 1; i < r.length; j = i++) {
        const [ax, ay] = r[i]!;
        const [bx, by] = r[j]!;
        if (ay > y !== by > y) cuts.push(((bx - ax) * (y - ay)) / (by - ay) + ax);
      }
    cuts.sort((a, b) => a - b);
    for (let i = 0; i + 1 < cuts.length; i += 2) {
      const wide = cuts[i + 1]! - cuts[i]!;
      if (!best || wide > best.wide * 1.3) best = { at: [(cuts[i]! + cuts[i + 1]!) / 2, y], wide };
    }
  }
  return best?.at ?? ring[0]!;
}
/** `Math.min` takes only so many arguments. */
const bounded = (v: number[]) => {
  if (v.length < 50_000) return v;
  let [a, b] = [Infinity, -Infinity];
  for (const x of v) [a, b] = [Math.min(a, x), Math.max(b, x)];
  return [a, b];
};
