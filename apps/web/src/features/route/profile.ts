import type { LngLat } from '@jafari/maps';
import type { ElevationProfile } from '../../lib/api';
import { haversine } from '../../lib/geo';

/** Round marks 1-2-5 inside `[from, to]`, at most `count` of them. */
export function ticks(from: number, to: number, count: number): number[] {
  const raw = (to - from) / count;
  if (!(raw > 0)) return [from];
  const pow = 10 ** Math.floor(Math.log10(raw));
  const step = ([1, 2, 5].find((k) => k * pow >= raw) ?? 10) * pow;
  const out: number[] = [];
  for (let k = Math.ceil(from / step); k * step <= to; k++) out.push(k * step);
  return out;
}

/** A flat street must look flat: the scale never covers less than this, metres. */
const LEAST_SPAN = 50;
export function heightRange({ min, max }: Pick<ElevationProfile, 'min' | 'max'>): [number, number] {
  const pad = Math.max((max - min) * 0.08, (LEAST_SPAN - (max - min)) / 2);
  return [min - pad, max + pad];
}

/** Stretches of known heights; between them the line breaks. */
export function runs(p: Pick<ElevationProfile, 'distance' | 'height'>): [number, number][][] {
  const out: [number, number][][] = [];
  let open: [number, number][] | null = null;
  p.height.forEach((h, i) => {
    if (h === null) open = null;
    else {
      if (!open) out.push((open = []));
      open.push([p.distance[i]!, h]);
    }
  });
  return out;
}

/** Index of the sample closest to `x`; the distances ascend. */
export function nearest(distances: readonly number[], x: number): number {
  let [lo, hi] = [0, distances.length - 1];
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (distances[mid]! <= x) lo = mid;
    else hi = mid;
  }
  return x - distances[lo]! <= distances[hi]! - x ? lo : hi;
}

/** Finds the place at a share (0…1) of the way along the line. */
export function walker(line: readonly LngLat[]): (share: number) => LngLat {
  const at = [0];
  for (let i = 1; i < line.length; i++) at.push(at[i - 1]! + haversine(line[i - 1]!, line[i]!));
  const total = at.at(-1)!;
  return (share) => {
    const want = Math.max(0, Math.min(1, share)) * total;
    let [lo, hi] = [0, line.length - 1];
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (at[mid]! <= want) lo = mid;
      else hi = mid;
    }
    const [a, b] = [line[lo]!, line[hi]!];
    const part = at[hi]! > at[lo]! ? (want - at[lo]!) / (at[hi]! - at[lo]!) : 0;
    return [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
  };
}
