import type { JafariMap, LngLat } from '@jafari/maps';
import { angle, towards } from './geo';

/** As many places as the server answers for at once. */
export const MOST = 512;
const GOLDEN = 180 * (3 - Math.sqrt(5));
const round = (p: LngLat): LngLat => [+p[0].toFixed(5), +p[1].toFixed(5)];

/** Places spread evenly over a cap of the sphere: a spiral in which every one has the same piece of the ground. `reach` in radians, π is the whole. */
export const cap = (centre: LngLat, reach: number, n: number): LngLat[] =>
  Array.from({ length: n }, (_, i) => round(towards(centre, (i * GOLDEN) % 360, Math.acos(1 - ((i + 0.5) / n) * (1 - Math.cos(reach))), 1)));

/** The same over what the window shows between the sheet and the edges. */
export function onScreen(map: JafariMap, centre: LngLat, [x0, y0, x1, y1]: [number, number, number, number]): LngLat[] {
  const seen = (p: LngLat) => {
    const [x, y] = map.project(p);
    if (!(x >= x0 && x <= x1 && y >= y0 && y <= y1)) return false;
    // The far side has a place on the screen too, but the screen shows another one there.
    const back = map.unproject([x, y]);
    return back.every(Number.isFinite) && angle(p, back) < 0.02;
  };
  const edge = [0, 0.5, 1].flatMap((i) => [0, 0.5, 1].map((j) => map.unproject([x0 + (x1 - x0) * i, y0 + (y1 - y0) * j])));
  // Where the ray misses the globe the horizon is in sight.
  const reach = edge.every((p) => p.every(Number.isFinite)) ? Math.min(Math.PI / 2, Math.max(...edge.map((p) => angle(centre, p))) * 1.05) : Math.PI / 2;
  let n = MOST;
  let list = cap(centre, reach, n).filter(seen);
  if (list.length && list.length < MOST * 0.8) {
    n = Math.min(12_000, Math.floor((MOST * 0.92 * n) / list.length));
    list = cap(centre, reach, n).filter(seen);
  }
  // Too many by a few: taken out evenly, not from one end.
  return list.length > MOST ? Array.from({ length: MOST }, (_, i) => list[Math.floor((i * list.length) / MOST)]!) : list;
}

export interface Numbers {
  least: number;
  most: number;
  mean: number;
  middle: number;
  /** Shares of the points, 0…1, in even steps from the least to the most. */
  bins: number[];
}
export function numbersOf(values: readonly number[], steps = 16): Numbers | null {
  if (!values.length) return null;
  const v = [...values].sort((a, b) => a - b);
  const [least, most] = [v[0]!, v.at(-1)!];
  const bins = Array<number>(most > least ? steps : 1).fill(0);
  for (const x of v) bins[most > least ? Math.min(steps - 1, Math.floor(((x - least) / (most - least)) * steps)) : 0]! += 1 / v.length;
  return { least, most, mean: v.reduce((s, x) => s + x, 0) / v.length, middle: v[Math.floor((v.length - 1) / 2)]!, bins };
}
/** How often every kind is met, the most frequent first. */
export function sharesOf(values: readonly number[]): [kind: number, share: number][] {
  const n = new Map<number, number>();
  for (const x of values) n.set(x, (n.get(x) ?? 0) + 1);
  return [...n].map(([k, m]): [number, number] => [k, m / values.length]).sort((a, b) => b[1] - a[1]);
}
