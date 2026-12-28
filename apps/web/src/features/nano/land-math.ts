import type { Bounds, LngLat } from '@jafari/maps';

/* What is counted from a rectangle of heights: what is seen, volumes, slopes, a way across country, the Sun on a slope. No network and no page: it runs in a worker. */

/** Rows from the north, evenly in degrees, as /ground answers. */
export interface Grid {
  bbox: Bounds;
  columns: number;
  rows: number;
  /** Metres above the sea at the middle of a cell; `NaN`: not known. */
  heights: Float32Array;
  /** Bits of `KIND`; `null`: it was not asked or not known. */
  cover: Uint8Array | null;
  /** Between the points of the source, metres. */
  detail: number;
}
export const KIND = { water: 1, road: 2, rail: 4, built: 8, forest: 16, wet: 32 } as const;
const RAD = Math.PI / 180;
/** Of the mean sphere, metres; a degree of it. */
const EARTH = 6_371_008.8;
const DEGREE = EARTH * RAD;

/** The sides of a cell, metres. */
export const cellOf = (g: Pick<Grid, 'bbox' | 'columns' | 'rows'>): [number, number] => {
  const [w, s, e, n] = g.bbox;
  return [((e - w) / g.columns) * DEGREE * Math.cos(((s + n) / 2) * RAD), ((n - s) / g.rows) * DEGREE];
};
export const middleOf = (g: Pick<Grid, 'bbox' | 'columns' | 'rows'>, i: number): LngLat => {
  const [w, s, e, n] = g.bbox;
  return [w + ((e - w) * ((i % g.columns) + 0.5)) / g.columns, n - ((n - s) * (Math.floor(i / g.columns) + 0.5)) / g.rows];
};
/** The number of the cell a place is in; -1: outside. */
export function cellAt(g: Pick<Grid, 'bbox' | 'columns' | 'rows'>, [x, y]: LngLat): number {
  const [w, s, e, n] = g.bbox;
  const [c, r] = [Math.floor(((x - w) / (e - w)) * g.columns), Math.floor(((n - y) / (n - s)) * g.rows)];
  return c >= 0 && r >= 0 && c < g.columns && r < g.rows ? r * g.columns + c : -1;
}

/** Light bends down with the air by so much of the curve of the Earth, radio waves by more. */
export const BEND = { light: 0.13, radio: 0.25 } as const;
/** How far a place `d` metres away has sunk below the level line. */
export const drop = (d: number, bend: number) => (d * d * (1 - bend)) / (2 * EARTH);
/** Radius of the first zone of Fresnel, metres. */
export const fresnel = (d1: number, d2: number, mhz: number) => Math.sqrt(((299.792458 / mhz) * d1 * d2) / (d1 + d2));

export interface Look {
  /** Where from, and how high above the ground the eye or the antenna is, metres. */
  at: LngLat;
  above: number;
  /** How high above the ground is what is looked at. */
  target: number;
  /** Metres. */
  reach: number;
  bend: number;
  /** With a frequency the way must also be free around the line. */
  mhz?: number;
}
/** 0: not seen, 1: seen, but the zone around the line is not free, 2: seen, 3: farther than asked, 4: height not known. */
export type Sight = 0 | 1 | 2 | 3 | 4;
/** So much of the first zone must be free. */
const FREE = 0.6;

export function sightOf(g: Grid, look: Look): Uint8Array {
  const out = new Uint8Array(g.columns * g.rows).fill(3);
  const start = cellAt(g, look.at);
  if (start < 0 || Number.isNaN(g.heights[start]!)) return out.fill(4);
  const [cx, cy] = cellOf(g);
  const [sc, sr] = [start % g.columns, Math.floor(start / g.columns)];
  const eye = g.heights[start]! + look.above;
  const { columns, rows, heights } = g;
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < columns; c++) {
      const i = r * columns + c;
      const [dc, dr] = [c - sc, r - sr];
      const d = Math.hypot(dc * cx, dr * cy);
      if (d > look.reach) continue;
      const h = heights[i]!;
      if (Number.isNaN(h)) {
        out[i] = 4;
        continue;
      }
      const n = Math.max(Math.abs(dc), Math.abs(dr));
      if (n < 2) {
        out[i] = 2;
        continue;
      }
      // The line itself falls evenly; the ground below it sinks with the curve of the Earth.
      const end = h + look.target - drop(d, look.bend);
      let sight: Sight = 2;
      for (let k = 1; k < n; k++) {
        const t = k / n;
        const [x, y] = [sc + dc * t, sr + dr * t];
        // One of the two is whole: between the two cells the ray goes through.
        const [x0, y0] = [Math.floor(x), Math.floor(y)];
        const [fx, fy] = [x - x0, y - y0];
        const a = heights[y0 * columns + x0]!;
        const b = fx ? heights[y0 * columns + x0 + 1]! : fy ? heights[(y0 + 1) * columns + x0]! : a;
        const ground = a + (b - a) * (fx || fy) - drop(d * t, look.bend);
        // An unknown height hides nothing: that is said with the answer.
        if (Number.isNaN(ground)) continue;
        const free = eye + (end - eye) * t - ground;
        if (free < 0) {
          sight = 0;
          break;
        }
        if (look.mhz && sight === 2 && free < FREE * fresnel(d * t, d * (1 - t), look.mhz)) sight = 1;
      }
      out[i] = sight;
    }
  out[start] = 2;
  return out;
}

export interface Link {
  /** The least of free space between the line and the ground, metres; below zero it is cut. */
  least: number;
  /** Where that is, from 0 to 1. */
  at: number;
  /** The least share of the first zone that is free; 0.6 is enough. */
  zone: number | null;
}
/** Two places over a row of heights between them, evenly spaced. */
export function linkOf(heights: readonly (number | null)[], length: number, from: number, to: number, mhz: number | null, bend: number): Link | null {
  const [first, last] = [heights[0], heights.at(-1)];
  if (first == null || last == null) return null;
  const [a, b] = [first + from, last + to - drop(length, bend)];
  let best: Link | null = null;
  let share = Infinity;
  for (let i = 1; i < heights.length - 1; i++) {
    const h = heights[i];
    if (h == null) continue;
    const t = i / (heights.length - 1);
    const free = a + (b - a) * t - (h - drop(length * t, bend));
    if (mhz) share = Math.min(share, free / fresnel(length * t, length * (1 - t), mhz));
    if (!best || free < best.least) best = { least: free, at: t, zone: null };
  }
  return best && { ...best, zone: mhz ? share : null };
}

/** Rise over run and the way down, clockwise from the north in degrees, by the eight neighbours (Horn, 1981). `NaN` at the edge of what is known. */
export function slopesOf(g: Grid): { slope: Float32Array; aspect: Float32Array } {
  const { columns, rows, heights: h } = g;
  const [cx, cy] = cellOf(g);
  const slope = new Float32Array(columns * rows).fill(NaN);
  const aspect = new Float32Array(columns * rows).fill(NaN);
  for (let r = 1; r < rows - 1; r++)
    for (let c = 1; c < columns - 1; c++) {
      const i = r * columns + c;
      const [a, b, d] = [i - columns, i, i + columns];
      const east = (h[a + 1]! + 2 * h[b + 1]! + h[d + 1]! - h[a - 1]! - 2 * h[b - 1]! - h[d - 1]!) / (8 * cx);
      const north = (h[a - 1]! + 2 * h[a]! + h[a + 1]! - h[d - 1]! - 2 * h[d]! - h[d + 1]!) / (8 * cy);
      slope[i] = Math.hypot(east, north);
      aspect[i] = (Math.atan2(-east, -north) / RAD + 360) % 360;
    }
  return { slope, aspect };
}

/** Cells whose middle is in a ring. */
export function insideOf(g: Pick<Grid, 'bbox' | 'columns' | 'rows'>, ring: readonly LngLat[]): Uint8Array {
  const out = new Uint8Array(g.columns * g.rows);
  const [w, s, e, n] = g.bbox;
  for (let r = 0; r < g.rows; r++) {
    const y = n - ((n - s) * (r + 0.5)) / g.rows;
    const cuts: number[] = [];
    ring.forEach((a, i) => {
      const b = ring[(i + 1) % ring.length]!;
      if (a[1] > y !== b[1] > y) cuts.push(a[0] + ((y - a[1]) / (b[1] - a[1])) * (b[0] - a[0]));
    });
    cuts.sort((a, b) => a - b);
    for (let k = 0; k + 1 < cuts.length; k += 2) {
      const edge = (x: number) => Math.min(g.columns, Math.max(0, Math.ceil(((x - w) / (e - w)) * g.columns - 0.5)));
      out.fill(1, r * g.columns + edge(cuts[k]!), r * g.columns + Math.max(edge(cuts[k]!), edge(cuts[k + 1]!)));
    }
  }
  return out;
}

export interface Dig {
  /** The level it is made even at, metres above the sea. */
  level: number;
  /** Cubic metres to take away and to bring. */
  cut: number;
  fill: number;
  area: number;
  low: number;
  high: number;
  mean: number;
  /** So much would come out on ground that is even in truth: the noise of the model alone, for each of the two. */
  noise: number;
  steep: boolean;
}
/** Height that nine of ten points of the model keep to beside their neighbours, metres: on slopes up to 20 % and on steeper ones (Copernicus DEM, Product Handbook). */
export const ERROR = { even: 2, steep: 4 } as const;
/** `level`: without it as much is taken away as is brought. */
export function digOf(g: Grid, ring: readonly LngLat[], level: number | null): Dig | null {
  const inside = insideOf(g, ring);
  const [cx, cy] = cellOf(g);
  const { slope } = slopesOf(g);
  let [n, sum, low, high, tilt, tilts] = [0, 0, Infinity, -Infinity, 0, 0];
  let missing = 0;
  inside.forEach((on, i) => {
    if (!on) return;
    const h = g.heights[i]!;
    if (Number.isNaN(h)) return void missing++;
    n++;
    sum += h;
    low = Math.min(low, h);
    high = Math.max(high, h);
    if (!Number.isNaN(slope[i]!)) [tilt, tilts] = [tilt + slope[i]!, tilts + 1];
  });
  // Half a plot is not the volume of a plot.
  if (!n || missing > n * 0.02) return null;
  const mean = sum / n;
  const at = level ?? mean;
  let [cut, fill] = [0, 0];
  inside.forEach((on, i) => {
    const h = g.heights[i]!;
    if (!on || Number.isNaN(h)) return;
    if (h > at) cut += h - at;
    else fill += at - h;
  });
  const cell = cx * cy;
  const steep = tilts > 0 && tilt / tilts > 0.2;
  // 90 % within the error is 1.645 of the deviation, and the mean of the upper half of a bell is 0.4 of it.
  const noise = ((steep ? ERROR.steep : ERROR.even) / 1.645) * 0.4 * n * cell;
  return { level: at, cut: cut * cell, fill: fill * cell, area: n * cell, low, high, mean, noise, steep };
}

/** How many times dearer a metre is than on even open ground. */
export interface Weights {
  /** For every 10 % of slope as much again. */
  slope: number;
  water: number;
  built: number;
  forest: number;
  wet: number;
  /** On or beside a road; less than 1 draws the way to it. */
  road: number;
}
export const WEIGHTS: Weights = { slope: 1, water: 15, built: 30, forest: 2, wet: 4, road: 0.8 };
export interface Trace {
  line: LngLat[];
  length: number;
  /** In metres of even open ground, of the way and of the straight line. */
  cost: number;
  straight: { length: number; cost: number | null };
  /** Metres over each. */
  over: { water: number; built: number; forest: number; wet: number; road: number };
  up: number;
  steepest: number;
}

function heap() {
  const keys: number[] = [];
  const items: number[] = [];
  return {
    push(k: number, v: number) {
      let i = keys.length;
      while (i > 0) {
        const p = (i - 1) >> 1;
        if (keys[p]! <= k) break;
        [keys[i], items[i]] = [keys[p]!, items[p]!];
        i = p;
      }
      [keys[i], items[i]] = [k, v];
    },
    pop(): [number, number] | null {
      if (!keys.length) return null;
      const top: [number, number] = [keys[0]!, items[0]!];
      const [k, v] = [keys.pop()!, items.pop()!];
      const n = keys.length;
      if (n) {
        let i = 0;
        for (;;) {
          let c = 2 * i + 1;
          if (c >= n) break;
          if (c + 1 < n && keys[c + 1]! < keys[c]!) c++;
          if (keys[c]! >= k) break;
          [keys[i], items[i]] = [keys[c]!, items[c]!];
          i = c;
        }
        [keys[i], items[i]] = [k, v];
      }
      return top;
    },
  };
}

const factor = (kind: number, w: Weights) => {
  // A bridge or a street between houses is a road first of all.
  if (kind & KIND.road) return w.road;
  return Math.max(kind & KIND.water ? w.water : 1, kind & KIND.built ? w.built : 1, kind & KIND.forest ? w.forest : 1, kind & KIND.wet ? w.wet : 1);
};
/** Sixteen ways out of a cell: with eight a way would go in stairs. */
const STEPS = [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [1, -1], [-1, 1], [-1, -1], [2, 1], [2, -1], [-2, 1], [-2, -1], [1, 2], [1, -2], [-1, 2], [-1, -2]] as const;

/** The cheapest way from one place to another; `null`: they are not joined by known heights. */
export function traceOf(g: Grid, from: LngLat, to: LngLat, w: Weights): Trace | null {
  const [a, b] = [cellAt(g, from), cellAt(g, to)];
  if (a < 0 || b < 0 || a === b) return null;
  const { columns, rows, heights } = g;
  const [cx, cy] = cellOf(g);
  const kinds = g.cover ?? new Uint8Array(columns * rows);
  const factors = Float32Array.from(kinds, (k) => factor(k, w));
  const least = Math.min(1, w.road, w.forest, w.wet, w.water, w.built);
  const steps = STEPS.map(([dc, dr]) => ({ dc, dr, m: Math.hypot(dc * cx, dr * cy) }));
  const between = (i: number, j: number, m: number, dc: number, dr: number): number => {
    const rise = Math.abs(heights[j]! - heights[i]!) / m;
    let f = (factors[i]! + factors[j]!) / 2;
    // Between the two there are two more cells unless it goes straight: nothing thin is jumped over.
    const [p, q] = dc && dr ? (Math.abs(dc) === 2 ? [i + Math.sign(dc), j - Math.sign(dc)] : Math.abs(dr) === 2 ? [i + Math.sign(dr) * columns, j - Math.sign(dr) * columns] : [i + dc, i + dr * columns]) : [i, j];
    if (Number.isNaN(heights[p]! + heights[q]!)) return Infinity;
    f = Math.max(f, Math.min(factors[p]!, factors[q]!));
    return m * (f + rise * 10 * w.slope);
  };
  const [bc, br] = [b % columns, Math.floor(b / columns)];
  const left = (i: number) => Math.hypot(((i % columns) - bc) * cx, (Math.floor(i / columns) - br) * cy) * least;
  const cost = new Float64Array(columns * rows).fill(Infinity);
  const before = new Int32Array(columns * rows).fill(-1);
  const done = new Uint8Array(columns * rows);
  const open = heap();
  cost[a] = 0;
  open.push(left(a), a);
  for (let top = open.pop(); top; top = open.pop()) {
    const i = top[1];
    if (done[i]) continue;
    done[i] = 1;
    if (i === b) break;
    const [c, r] = [i % columns, Math.floor(i / columns)];
    for (const { dc, dr, m } of steps) {
      const [x, y] = [c + dc, r + dr];
      if (x < 0 || y < 0 || x >= columns || y >= rows) continue;
      const j = y * columns + x;
      if (done[j] || Number.isNaN(heights[j]!)) continue;
      const next = cost[i]! + between(i, j, m, dc, dr);
      if (next < cost[j]!) {
        cost[j] = next;
        before[j] = i;
        open.push(next + left(j), j);
      }
    }
  }
  if (!Number.isFinite(cost[b]!) || Number.isNaN(heights[a]!)) return null;
  const cells: number[] = [];
  for (let i = b; i >= 0; i = before[i]!) cells.push(i);
  cells.reverse();
  const over = { water: 0, built: 0, forest: 0, wet: 0, road: 0 };
  let [length, up, steepest] = [0, 0, 0];
  for (let k = 1; k < cells.length; k++) {
    const [i, j] = [cells[k - 1]!, cells[k]!];
    const m = Math.hypot(((j % columns) - (i % columns)) * cx, (Math.floor(j / columns) - Math.floor(i / columns)) * cy);
    length += m;
    const rise = heights[j]! - heights[i]!;
    up += Math.max(0, rise);
    steepest = Math.max(steepest, Math.abs(rise) / m);
    const kind = kinds[j]!;
    if (kind & KIND.road) over.road += m;
    else for (const k of ['water', 'built', 'forest', 'wet'] as const) if (kind & KIND[k]) over[k] += m;
  }
  // The straight line by the same prices.
  const [ac, ar] = [a % columns, Math.floor(a / columns)];
  const n = Math.max(Math.abs(bc - ac), Math.abs(br - ar));
  const whole = Math.hypot((bc - ac) * cx, (br - ar) * cy);
  let straight: number | null = 0;
  for (let k = 1, last = a; k <= n; k++) {
    const j = Math.round(ar + ((br - ar) * k) / n) * columns + Math.round(ac + ((bc - ac) * k) / n);
    const m = whole / n;
    straight = straight === null || Number.isNaN(heights[j]!) ? null : straight + m * ((factors[last]! + factors[j]!) / 2 + (Math.abs(heights[j]! - heights[last]!) / m) * 10 * w.slope);
    last = j;
  }
  return { line: [from, ...cells.slice(1, -1).map((i) => middleOf(g, i)), to], length, cost: cost[b]!, straight: { length: whole, cost: straight }, over, up, steepest };
}

/** Sun of a clear year on a slope beside even ground. `horizon`: how high the hills stand to each side, radians, evenly from the north. */
export function sunShare(lat: number, slope: number, aspect: number, horizon?: readonly number[]): number {
  let [tilted, even] = [0, 0];
  const phi = lat * RAD;
  const beta = Math.atan(slope);
  for (let day = 15; day < 365; day += 30) {
    const dec = 23.45 * RAD * Math.sin((2 * Math.PI * (284 + day)) / 365);
    for (let hour = 0.5; hour < 24; hour++) {
      const w = (hour - 12) * 15 * RAD;
      const sin = Math.sin(phi) * Math.sin(dec) + Math.cos(phi) * Math.cos(dec) * Math.cos(w);
      if (sin <= 0.02) continue;
      const alt = Math.asin(sin);
      // From the north, clockwise.
      const az = Math.atan2(-Math.sin(w) * Math.cos(dec), Math.cos(phi) * Math.sin(dec) - Math.sin(phi) * Math.cos(dec) * Math.cos(w));
      // Weaker through more air: a clear sky lets 0.7 of it through from straight above.
      const beam = 0.7 ** ((1 / sin) ** 0.678);
      even += beam * sin;
      if (horizon) {
        const k = Math.round((((az / (2 * Math.PI)) % 1) + 1) * horizon.length) % horizon.length;
        if (alt < horizon[k]!) continue;
      }
      tilted += beam * Math.max(0, sin * Math.cos(beta) + Math.cos(alt) * Math.sin(beta) * Math.cos(az - aspect * RAD));
    }
  }
  return even > 0 ? tilted / even : 0;
}
/** How high the hills stand around a place, radians, from the north clockwise. */
export function horizonOf(g: Grid, at: LngLat, sides = 36): number[] | null {
  const i = cellAt(g, at);
  if (i < 0 || Number.isNaN(g.heights[i]!)) return null;
  const [cx, cy] = cellOf(g);
  const [c, r, h] = [i % g.columns, Math.floor(i / g.columns), g.heights[i]!];
  const step = Math.min(cx, cy);
  return Array.from({ length: sides }, (_, k) => {
    const a = (k / sides) * 2 * Math.PI;
    let best = 0;
    for (let d = step * 2; ; d += step) {
      const [x, y] = [Math.round(c + (Math.sin(a) * d) / cx), Math.round(r - (Math.cos(a) * d) / cy)];
      if (x < 0 || y < 0 || x >= g.columns || y >= g.rows) return best;
      const v = g.heights[y * g.columns + x]!;
      if (!Number.isNaN(v)) best = Math.max(best, Math.atan2(v - drop(d, BEND.light) - h, d));
    }
  });
}

/** Mean of a square of `reach` cells to every side; unknown heights are left out. */
export function around(g: Grid, reach: number): Float32Array {
  const { columns, rows, heights } = g;
  const sum = new Float64Array((columns + 1) * (rows + 1));
  const many = new Float64Array((columns + 1) * (rows + 1));
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < columns; c++) {
      const h = heights[r * columns + c]!;
      const [k, up, left, both] = [(r + 1) * (columns + 1) + c + 1, r * (columns + 1) + c + 1, (r + 1) * (columns + 1) + c, r * (columns + 1) + c];
      sum[k] = sum[up]! + sum[left]! - sum[both]! + (Number.isNaN(h) ? 0 : h);
      many[k] = many[up]! + many[left]! - many[both]! + (Number.isNaN(h) ? 0 : 1);
    }
  const out = new Float32Array(columns * rows);
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < columns; c++) {
      const [t, b, l, e] = [Math.max(0, r - reach), Math.min(rows, r + reach + 1), Math.max(0, c - reach), Math.min(columns, c + reach + 1)];
      const of = (a: Float64Array) => a[b * (columns + 1) + e]! - a[t * (columns + 1) + e]! - a[b * (columns + 1) + l]! + a[t * (columns + 1) + l]!;
      out[r * columns + c] = of(sum) / of(many);
    }
  return out;
}
/** Everything not farther than so many cells from a cell of a kind. */
export function beside(g: Grid, kind: number, reach: number): Uint8Array {
  const of = { ...g, heights: Float32Array.from(g.cover ?? [], (k) => (k & kind ? 1 : 0)) };
  return Uint8Array.from(around(of, reach), (v) => (v > 0 ? 1 : 0));
}

export interface Patch {
  /** A polygon: the outer ring, then its holes. */
  rings: LngLat[][];
  cells: number;
  /** A place inside of it. */
  at: LngLat;
}
/** Cells that touch become areas with sharp corners, the largest first; those of fewer cells than `least` are left out. */
export function patchesOf(g: Pick<Grid, 'bbox' | 'columns' | 'rows'>, on: (i: number) => boolean, least = 1): Patch[] {
  const { columns, rows } = g;
  const [w, s, e, n] = g.bbox;
  const label = new Int32Array(columns * rows).fill(-1);
  const out: Patch[] = [];
  const corner = (c: number, r: number): LngLat => [w + ((e - w) * c) / columns, n - ((n - s) * r) / rows];
  for (let from = 0; from < label.length; from++) {
    if (label[from]! >= 0 || !on(from)) continue;
    const id = from;
    const cells = [from];
    label[from] = id;
    for (let k = 0; k < cells.length; k++) {
      const i = cells[k]!;
      const c = i % columns;
      for (const j of [c > 0 ? i - 1 : -1, c < columns - 1 ? i + 1 : -1, i - columns, i + columns])
        if (j >= 0 && j < label.length && label[j]! < 0 && on(j)) (label[j] = id), cells.push(j);
    }
    if (cells.length < least) continue;
    // Edges with the area on their right, by the corner they begin at.
    const edges = new Map<number, number[]>();
    const wide = columns + 1;
    const add = (a: number, b: number) => edges.set(a, [...(edges.get(a) ?? []), b]);
    const mine = (c: number, r: number) => c >= 0 && r >= 0 && c < columns && r < rows && label[r * columns + c] === id;
    for (const i of cells) {
      const [c, r] = [i % columns, Math.floor(i / columns)];
      const k = r * wide + c;
      if (!mine(c, r - 1)) add(k, k + 1);
      if (!mine(c + 1, r)) add(k + 1, k + 1 + wide);
      if (!mine(c, r + 1)) add(k + 1 + wide, k + wide);
      if (!mine(c - 1, r)) add(k + wide, k);
    }
    const rings: { ring: number[]; area: number }[] = [];
    for (const start of edges.keys()) {
      while (edges.get(start)?.length) {
        const ring: number[] = [];
        let at = start;
        let way = 0;
        do {
          const next = edges.get(at)!;
          // Where two corners touch the turn to the right keeps the two sides apart.
          const right = way === 1 ? wide : way === wide ? -1 : way === -1 ? -wide : 1;
          const k = next.length > 1 ? Math.max(0, next.indexOf(at + right)) : 0;
          const to = next.splice(k, 1)[0]!;
          if (!next.length) edges.delete(at);
          if (to - at !== way) ring.push(at);
          way = to - at;
          at = to;
        } while (at !== start);
        const xy = ring.map((v) => [v % wide, Math.floor(v / wide)] as const);
        rings.push({ ring, area: Math.abs(xy.reduce((sum, [x, y], i) => sum + x * xy[(i + 1) % xy.length]![1] - xy[(i + 1) % xy.length]![0] * y, 0)) });
      }
    }
    rings.sort((a, b) => b.area - a.area);
    // The cell of the area that is nearest to its middle.
    const [mc, mr] = cells.reduce(([a, b], i) => [a + (i % columns) / cells.length, b + Math.floor(i / columns) / cells.length], [0, 0]);
    const best = cells.reduce((a, i) => (Math.hypot((i % columns) - mc!, Math.floor(i / columns) - mr!) < Math.hypot((a % columns) - mc!, Math.floor(a / columns) - mr!) ? i : a), from);
    out.push({ rings: rings.map(({ ring }) => ring.map((v) => corner(v % wide, Math.floor(v / wide)))), cells: cells.length, at: middleOf(g, best) });
  }
  return out.sort((a, b) => b.cells - a.cells);
}
