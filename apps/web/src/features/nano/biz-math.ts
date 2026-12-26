import type { LngLat } from '@jafari/maps';

/* People in cells and branches with their zones: who is reached, by how many, by whom. Runs in biz-worker.ts. */

/** Of the population source: the middle of each cell and the people in it. */
export interface Cells {
  at: LngLat[];
  people: number[];
}
/** A circle, or outlines along the roads (polygons with holes). */
export type Zone = { at: LngLat; km: number; shape?: undefined } | { at: LngLat; km?: undefined; shape: LngLat[][][] };

const DEGREE = 111.195;
/** Kilometres, for places of one town or region. */
export const apart = (a: LngLat, b: LngLat) => Math.hypot((((b[0] - a[0] + 540) % 360) - 180) * Math.cos(((a[1] + b[1]) * Math.PI) / 360), b[1] - a[1]) * DEGREE;

function insideRings(p: LngLat, rings: readonly LngLat[][]): boolean {
  let inside = false;
  for (const r of rings)
    for (let i = 0, k = r.length - 1; i < r.length; k = i++) {
      const [a, b] = [r[i]!, r[k]!];
      if (a[1] > p[1] !== b[1] > p[1] && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]) inside = !inside;
    }
  return inside;
}
export const covers = (z: Zone, p: LngLat) => (z.shape ? z.shape.some((rings) => insideRings(p, rings)) : apart(z.at, p) <= z.km);

/** For every zone the numbers of its cells: a box first, a town has thousands of cells and hundreds of branches. */
function cellsIn(cells: Cells, zones: readonly Zone[]): number[][] {
  const order = cells.at.map((_, i) => i).sort((a, b) => cells.at[a]![1] - cells.at[b]![1]);
  const lats = order.map((i) => cells.at[i]![1]);
  const from = (lat: number) => {
    let [lo, hi] = [0, lats.length];
    while (lo < hi) {
      const m = (lo + hi) >> 1;
      if (lats[m]! < lat) lo = m + 1;
      else hi = m;
    }
    return lo;
  };
  return zones.map((z) => {
    let [s, n] = [Infinity, -Infinity];
    if (z.shape) for (const p of z.shape) for (const c of p[0]!) [s, n] = [Math.min(s, c[1]), Math.max(n, c[1])];
    else [s, n] = [z.at[1] - z.km / DEGREE, z.at[1] + z.km / DEGREE];
    return order.slice(from(s), from(n + 1e-9)).filter((i) => covers(z, cells.at[i]!));
  });
}

export interface Pair {
  a: number;
  b: number;
  /** In both zones. */
  people: number;
}
export interface Reached {
  /** In the window, in any zone, in more than one. */
  all: number;
  covered: number;
  twice: number;
  /** For every branch: in its zone, and in no other. */
  each: { people: number; alone: number }[];
  /** The largest first. */
  pairs: Pair[];
  /** For every cell: in how many zones. */
  times: Uint16Array;
}
export function reached(cells: Cells, zones: readonly Zone[]): Reached {
  const lists = cellsIn(cells, zones);
  const times = new Uint16Array(cells.at.length);
  for (const l of lists) for (const i of l) times[i]!++;
  const each = lists.map((l) => l.reduce((s, i) => ({ people: s.people + cells.people[i]!, alone: s.alone + (times[i] === 1 ? cells.people[i]! : 0) }), { people: 0, alone: 0 }));
  const both = new Map<number, number>();
  const by: number[][] = cells.at.map(() => []);
  // Zones are looked through in their order, so a pair has one name.
  lists.forEach((l, z) => l.forEach((i) => {
    for (const other of by[i]!) both.set(other * zones.length + z, (both.get(other * zones.length + z) ?? 0) + cells.people[i]!);
    by[i]!.push(z);
  }));
  const pairs = [...both].filter(([, n]) => n > 0).map(([k, people]) => ({ a: Math.floor(k / zones.length), b: k % zones.length, people })).sort((x, y) => y.people - x.people);
  const sum = (least: number) => cells.people.reduce((s, n, i) => s + (times[i]! >= least ? n : 0), 0);
  return { all: sum(0), covered: sum(1), twice: sum(2), each, pairs, times };
}

export interface Gap {
  at: LngLat;
  /** Whom a new branch with the same circle would reach and nobody reaches now. */
  people: number;
}
/** Where a new branch would reach the most of those whom nobody reaches: the best place, then the best one after it. */
export function gapsOf(cells: Cells, times: Uint16Array, km: number, most = 5): Gap[] {
  const left = cells.people.map((n, i) => (times[i] ? 0 : n));
  const key = (p: LngLat) => [Math.floor((p[1] * DEGREE) / km), Math.floor((p[0] * DEGREE * Math.cos((cells.at[0]![1] * Math.PI) / 180)) / km)] as const;
  const squares = new Map<string, number[]>();
  cells.at.forEach((p, i) => {
    if (!left[i]) return;
    const k = key(p).join();
    squares.set(k, [...(squares.get(k) ?? []), i]);
  });
  const near = (p: LngLat) => {
    const [y, x] = key(p);
    // The square of the first latitude is a little narrow farther north.
    return [-2, -1, 0, 1, 2].flatMap((dy) => [-2, -1, 0, 1, 2].flatMap((dx) => squares.get(`${y + dy},${x + dx}`) ?? [])).filter((i) => apart(cells.at[i]!, p) <= km);
  };
  const out: Gap[] = [];
  const lived = cells.at.flatMap((_, i) => (left[i] ? [i] : []));
  // What a place reaches only gets less: an old value is as much as it can be.
  let best = lived.map((i) => ({ i, n: near(cells.at[i]!).reduce((s, k) => s + left[k]!, 0) })).sort((a, b) => b.n - a.n);
  const first = best[0]?.n ?? 0;
  while (out.length < most && best.length) {
    const top = { i: -1, n: 0 };
    for (const b of best) {
      if (b.n <= top.n) break;
      b.n = near(cells.at[b.i]!).reduce((s, k) => s + left[k]!, 0);
      if (b.n > top.n) Object.assign(top, b);
    }
    if (top.i < 0 || top.n < Math.max(100, first * 0.1)) break;
    out.push({ at: cells.at[top.i]!, people: top.n });
    for (const k of near(cells.at[top.i]!)) left[k] = 0;
    best = best.sort((a, b) => b.n - a.n);
  }
  return out;
}

export interface Closing {
  /** In its zone now; of them those whom another branch reaches too; those who are left without one. */
  people: number;
  kept: number;
  left: number;
  /** For those who are left: to the nearest other branch, km, half of them have less. `null`: there is no other. */
  next: number | null;
  /** Numbers of the cells that are left. */
  cells: number[];
  /** Whom they will be nearest to. */
  to: { zone: number; people: number }[];
}
export function closing(cells: Cells, zones: readonly Zone[], which: number): Closing {
  const lists = cellsIn(cells, zones);
  const other = new Uint8Array(cells.at.length);
  lists.forEach((l, z) => z !== which && l.forEach((i) => (other[i] = 1)));
  const mine = lists[which]!;
  const sum = (l: readonly number[]) => l.reduce((s, i) => s + cells.people[i]!, 0);
  const left = mine.filter((i) => !other[i]);
  const to = new Map<number, number>();
  const far = left.flatMap((i) => {
    let [best, z] = [Infinity, -1];
    zones.forEach((o, k) => {
      const m = k === which ? Infinity : apart(o.at, cells.at[i]!);
      if (m < best) [best, z] = [m, k];
    });
    if (z < 0) return [];
    to.set(z, (to.get(z) ?? 0) + cells.people[i]!);
    return [[best, cells.people[i]!] as const];
  }).sort((a, b) => a[0] - b[0]);
  const half = far.reduce((s, x) => s + x[1], 0) / 2;
  let seen = 0;
  const next = far.find((x) => (seen += x[1]) >= half)?.[0] ?? null;
  return { people: sum(mine), kept: sum(mine) - sum(left), left: sum(left), next, cells: left, to: [...to].map(([zone, people]) => ({ zone, people })).sort((a, b) => b.people - a.people) };
}

export interface Territory {
  /** Convex, so it is in one piece. */
  ring: LngLat[];
  weight: number;
  items: number[];
}
/** The window cut by straight lines into `n` parts of nearly equal weight: every part is whole, and none lies in another. */
export function split(items: readonly { at: LngLat; weight: number }[], n: number, [w, s, e, north]: readonly [number, number, number, number]): Territory[] {
  const squeeze = Math.cos((((s + north) / 2) * Math.PI) / 180);
  const cut = (all: number[], ring: LngLat[], parts: number): Territory[] => {
    const weight = all.reduce((x, i) => x + items[i]!.weight, 0);
    if (parts < 2 || all.length < 2) return [{ ring, weight, items: all }];
    const one = Math.floor(parts / 2);
    let best: { rest: number; round: number; at: number; order: number[]; dir: LngLat } | null = null;
    // Of all directions the one that divides evenly and leaves no long strips.
    for (let k = 0; k < 12; k++) {
      const dir: LngLat = [Math.cos((k * Math.PI) / 12), Math.sin((k * Math.PI) / 12)];
      const along = (i: number) => items[i]!.at[0] * squeeze * dir[0] + items[i]!.at[1] * dir[1];
      const order = all.toSorted((a, b) => along(a) - along(b));
      const want = (weight * one) / parts;
      let [sum, m] = [0, 0];
      while (m < order.length - 1 && Math.abs(sum + items[order[m]!]!.weight - want) <= Math.abs(sum - want)) sum += items[order[m++]!]!.weight;
      m = Math.max(1, m);
      const size = (l: number[]) => {
        const [xs, ys] = [l.map((i) => items[i]!.at[0] * squeeze), l.map((i) => items[i]!.at[1])];
        return Math.hypot(max(xs) - min(xs), max(ys) - min(ys));
      };
      const round = Math.max(size(order.slice(0, m)), size(order.slice(m)));
      const rest = Math.abs(sum - want) / (weight || 1);
      if (!best || rest + round * 0.5 / (size(all) || 1) < best.rest + best.round * 0.5 / (size(all) || 1)) best = { rest, round, at: m, order, dir };
    }
    const { order, at, dir } = best!;
    const along = (p: LngLat) => p[0] * squeeze * dir[0] + p[1] * dir[1];
    const line = (along(items[order[at - 1]!]!.at) + along(items[order[at]!]!.at)) / 2;
    const half = (keep: 1 | -1): LngLat[] =>
      ring.flatMap((p, i) => {
        const q = ring[(i + 1) % ring.length]!;
        const [a, b] = [(along(p) - line) * keep, (along(q) - line) * keep];
        const t = a / (a - b);
        return [...(a >= 0 ? [p] : []), ...(a > 0 !== b > 0 && a !== b ? [[p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t] as LngLat] : [])];
      });
    return [...cut(order.slice(0, at), half(-1), one), ...cut(order.slice(at), half(1), parts - one)];
  };
  return cut(items.map((_, i) => i), [[w, s], [e, s], [e, north], [w, north]], n);
}
// A town has more cells than a call has room for arguments.
const min = (l: readonly number[]) => l.reduce((a, b) => Math.min(a, b), Infinity);
const max = (l: readonly number[]) => l.reduce((a, b) => Math.max(a, b), -Infinity);

/** Where the sum of the ways to all places is the least (Weiszfeld). */
export function middle(points: readonly LngLat[]): LngLat {
  let at: LngLat = [points.reduce((s, p) => s + p[0], 0) / points.length, points.reduce((s, p) => s + p[1], 0) / points.length];
  for (let i = 0; i < 100; i++) {
    let [x, y, all] = [0, 0, 0];
    for (const p of points) {
      const k = 1 / Math.max(0.01, apart(p, at));
      [x, y, all] = [x + p[0] * k, y + p[1] * k, all + k];
    }
    const next: LngLat = [x / all, y / all];
    if (apart(next, at) < 0.005) return next;
    at = next;
  }
  return at;
}
/** Of a table of times: the place with the least sum there and back. Places without a way are counted, not hidden. */
export function depot(durations: readonly (readonly (number | null)[])[], stops: readonly number[]): { at: number; sum: number; lost: number }[] {
  return durations
    .map((row, at) => {
      let [sum, lost] = [0, 0];
      for (const s of stops) {
        const [a, b] = [row[s], durations[s]?.[at]];
        if (a == null || b == null) lost++;
        else sum += a + b;
      }
      return { at, sum, lost };
    })
    .sort((a, b) => a.lost - b.lost || a.sum - b.sum);
}

export type BizJob = { do: 'reached'; cells: Cells; zones: Zone[]; gaps: number | null } | { do: 'closing'; cells: Cells; zones: Zone[]; which: number } | { do: 'split'; items: { at: LngLat; weight: number }[]; n: number; box: [number, number, number, number] };
export type BizDone<J extends BizJob> = J extends { do: 'reached' } ? { reached: Reached; gaps: Gap[] } : J extends { do: 'closing' } ? Closing : Territory[];
export function workBiz<J extends BizJob>(j: J): BizDone<J> {
  const job: BizJob = j;
  const run = () => {
    if (job.do === 'closing') return closing(job.cells, job.zones, job.which);
    if (job.do === 'split') return split(job.items, job.n, job.box);
    const r = reached(job.cells, job.zones);
    return { reached: r, gaps: job.gaps === null || !job.cells.at.length ? [] : gapsOf(job.cells, r.times, job.gaps) };
  };
  return run() as BizDone<J>;
}
