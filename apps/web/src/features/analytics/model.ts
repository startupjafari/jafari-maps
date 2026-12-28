import type { Bounds } from '@jafari/maps';
import { onEarth } from '../../lib/geo';
import type { Measure } from '../../lib/nav';
import { isObject } from '../../lib/storage';

/** The answer of /analytics/hexes, docs/ANALYTICS.md. */
export interface HexAnswer {
  /** What the numbers are, as the server says it; the grid may be coarser than asked. */
  unit: string;
  resolution: number;
  cells: string[];
  values: number[];
  max: number;
  /** Objects or people, whatever is measured. */
  total: number;
  layers: { id: string; total: number }[];
  /** Some countries are still being prepared. */
  partial: boolean;
  /** A source has more objects than are counted. */
  truncated: boolean;
  /** People of larger cells were divided equally. */
  estimated: boolean;
  /** Objects where nobody is known to live: they are in no cell. */
  withoutPeople: number;
  sources: { id: string; observed: string | null }[];
}

const number = (v: unknown, or = 0) => (typeof v === 'number' && Number.isFinite(v) ? v : or);
const list = (v: unknown) => (Array.isArray(v) ? v.filter(isObject) : []);

/** `null`: not an answer. The cells and their values go in pairs, so a damaged pair would shift all the others. */
export function readHexes(v: unknown): HexAnswer | null {
  if (!isObject(v) || !Array.isArray(v.cells) || !Array.isArray(v.values) || v.cells.length !== v.values.length || typeof v.unit !== 'string') return null;
  if (!v.cells.every((c) => typeof c === 'string') || !v.values.every((x) => typeof x === 'number' && x >= 0)) return null;
  return {
    unit: v.unit,
    resolution: number(v.resolution),
    cells: v.cells,
    values: v.values,
    max: number(v.max),
    total: number(v.total),
    layers: list(v.layers).map((l) => ({ id: String(l.id), total: number(l.total) })),
    partial: v.partial === true,
    truncated: v.truncated === true,
    estimated: v.estimated === true,
    withoutPeople: number(v.without_people),
    sources: list(v.sources).map((s) => ({ id: String(s.id), observed: typeof s.observed === 'string' ? s.observed : null })),
  };
}

export const ofObjects = (m: Measure) => m === 'count' || m === 'density' || m === 'per_thousand';
export const ofPeople = (m: Measure) => m !== 'count' && m !== 'density';
/** Heat adds up what is near: of rates the sum means nothing. */
export const HEAT_MEASURES: readonly Measure[] = ['count', 'population'];

// ------------------------------------------------------------------ window --

export interface Window {
  bbox: Bounds;
  zoom: number;
}
const LAT = 85;
/** The window on a grid of about 256 px: a small move of the map asks for nothing new, and a return finds the answer kept. */
export function snapped([w, s, e, n]: Bounds, zoom: number): Window {
  const x = 360 / 2 ** (Math.floor(Math.max(0, zoom)) + 1);
  const middle = Math.min(80, Math.abs(s + n) / 2);
  const y = x * 2 ** Math.round(Math.log2(Math.cos((middle * Math.PI) / 180)));
  const out = (v: number, step: number, up: boolean) => +((up ? Math.ceil(v / step - 1e-9) : Math.floor(v / step + 1e-9)) * step).toFixed(6);
  return { bbox: onEarth([out(w, x, false), Math.max(-LAT, out(s, y, false)), out(e, x, true), Math.min(LAT, out(n, y, true))]), zoom: Math.round(zoom * 4) / 4 };
}
/** Of the analytics: beyond the 180th meridian the west is larger than the east. */
export const asked = ([w, s, e, n]: Bounds): Bounds => [w, s, e > 180 ? +(e - 360).toFixed(6) : e, n];

/** Average side of a cell of H3 by resolution, metres: h3geo.org, table of cell statistics. */
const SIDES = [1_281_256, 483_057, 182_513, 68_979, 26_072, 9_854, 3_725, 1_406, 531, 201, 76, 29, 11, 4.1, 1.5, 0.58];
export const sideOf = (resolution: number) => SIDES[resolution] ?? 0;
/** One grid deeper than that of the screen: a side is the square root of 7 times shorter. */
export const DEEPER = Math.log2(Math.sqrt(7));

// ----------------------------------------------------------------- classes --

/** From little to much, for every theme its own: docs/MAP_ENGINE.md. */
export const RAMPS = {
  dark: ['#1c5697', '#2472c4', '#3b8fe0', '#67aff1', '#9bcffa', '#d6ecff'],
  light: ['#79abe8', '#5792dd', '#3a7acb', '#2560af', '#17488d', '#0c2f63'],
} as const;
export const FLAT = 0.72;

export interface Scale {
  /** Where each class begins; the first one with the least value there is. */
  from: number[];
  max: number;
  colors: string[];
}

/** 1, 2, 5, 10, 20 … above `lo` and not above `hi`. */
function round125(lo: number, hi: number): number[] {
  const out: number[] = [];
  for (let p = Math.floor(Math.log10(lo)); p <= Math.log10(hi) + 1 && out.length < 200; p++)
    for (const k of [1, 2, 5]) {
      const v = Number(`${k}e${p}`);
      if (v > lo && v <= hi) out.push(v);
    }
  return out;
}

/**
 * Up to six classes with round bounds. A few cells of a city have a hundred times more than all the rest: the bounds go by orders and
 * not by equal steps, and the most and the least of the cells do not stretch them.
 */
export function scaleOf(values: readonly number[], theme: 'dark' | 'light'): Scale | null {
  if (!values.length) return null;
  const up = [...values].sort((a, b) => a - b);
  const at = (q: number) => up[Math.min(up.length - 1, Math.floor(q * up.length))]!;
  const [min, max] = [up[0]!, up.at(-1)!];
  const all = round125(Math.max(at(0.05), 1e-9), Math.max(at(0.98), at(0.05)));
  const some = all.length <= 5 ? all : [0, 1, 2, 3, 4].map((i) => all[Math.round((i * (all.length - 1)) / 4)]!);
  const from = [min, ...some];
  const ramp = RAMPS[theme];
  return { from, max, colors: from.map((_, i) => ramp[from.length < 2 ? 3 : Math.round((i * (ramp.length - 1)) / (from.length - 1))]!) };
}
export function classAt(from: readonly number[], v: number): number {
  let i = from.length - 1;
  while (i > 0 && v < from[i]!) i--;
  return i;
}

/** The highest column on the screen, px. The height is proportional to the value: twice as high is twice as much. */
export const TALLEST = 150;
export const heightsOf = (values: readonly number[], max: number, metres: number) => values.map((v) => (max > 0 ? Math.min(1e6, (v / max) * TALLEST * metres) : 0));
/** The engine draws no more columns in this profile, the rest are flat. */
export const COLUMNS = { performance: 0, balanced: 5000, ultra: 20_000 } as const;

/** As many digits as the server gives. */
export const digitsOf = (v: number, significant: number) => (v > 0 ? Math.min(8, Math.max(0, significant - 1 - Math.floor(Math.log10(v)))) : 0);
