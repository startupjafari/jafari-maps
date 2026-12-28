import { within } from './checks.js';
import { parseColor } from './color.js';
import type { Engine } from './engine.js';
import type { Bounds, WindField } from './types.js';

/** For a legend, CSS pixels for one metre a second: particles go so far in a second; arrows are so long, but 7 at least and 46 at most. */
export const WIND_SCALE = { pace: 8, arrow: 2.5 } as const;

/** Numbers on a grid whose outer points lie on the bounds, row by row from the north; `NaN`: no data. */
export interface NumberField {
  bounds: Bounds;
  columns: number;
  rows: number;
  planes: Float32Array[];
}

export interface Wind extends WindField {
  color: Float32Array;
  density: number;
  ms: number;
}

const LARGEST = 2048;
const HEAD = 48;
const GAP = -32768;

/** Not a TypeError text of its own for every number: these come from servers, not from people. */
function grid(bounds: Bounds, columns: number, rows: number): void {
  const [w, s, e, n] = bounds;
  const side = (v: number) => Number.isInteger(v) && v >= 2 && v <= LARGEST;
  if (!bounds.every(Number.isFinite) || !(w < e && e - w <= 360 && w >= -540 && w <= 540 && s < n && s >= -90 && n <= 90)) throw new TypeError('bounds are west, south, east, north');
  if (!side(columns) || !side(rows)) throw new TypeError(`A field has 2 to ${LARGEST} columns and rows`);
}

/** Reads `application/x-jafari-field` as `/sources/{id}/fields/…` answers it. Anything else is a `TypeError`. */
export function readField(data: ArrayBuffer): NumberField {
  const v = new DataView(data);
  if (v.byteLength < HEAD || v.getUint32(0) !== 0x4a464c31) throw new TypeError('Not a field of numbers');
  const planes = v.getUint8(4);
  const bounds = [8, 16, 24, 32].map((i) => v.getFloat64(i, true)) as unknown as Bounds;
  const columns = v.getUint16(40, true);
  const rows = v.getUint16(42, true);
  const unit = v.getFloat32(44, true);
  grid(bounds, columns, rows);
  const n = columns * rows;
  if (planes < 1 || planes > 8 || !(unit > 0 && unit < 1e9) || v.byteLength !== HEAD + planes * n * 2) throw new TypeError('A damaged field of numbers');
  // The unit is a decimal fraction that `f32` holds inexactly.
  const step = Number(unit.toPrecision(7));
  const plane = (_: unknown, p: number) =>
    Float32Array.from({ length: n }, (_, i) => {
      const x = v.getInt16(HEAD + (p * n + i) * 2, true);
      return x === GAP ? NaN : x * step;
    });
  return { bounds, columns, rows, planes: Array.from({ length: planes }, plane) };
}

/** The two planes of wind, for `setWind`. */
export function windOf(f: NumberField): WindField {
  const [east, north] = f.planes;
  if (f.planes.length !== 2 || !east || !north) throw new TypeError('A field of wind has two planes');
  return { bounds: f.bounds, columns: f.columns, rows: f.rows, east, north };
}

export function checkWind(f: WindField, o: { color?: string; density?: number; ms?: number } = {}): Wind {
  if (!Array.isArray(f.bounds) || f.bounds.length !== 4) throw new TypeError('bounds are west, south, east, north');
  grid(f.bounds, f.columns, f.rows);
  const n = f.columns * f.rows;
  for (const v of [f.east, f.north]) {
    if (!(v instanceof Float32Array) || v.length !== n) throw new TypeError(`A field of ${f.columns} × ${f.rows} needs a Float32Array of ${n} numbers`);
  }
  return {
    bounds: [...f.bounds],
    columns: f.columns,
    rows: f.rows,
    // The page may go on using its own.
    east: f.east.slice(),
    north: f.north.slice(),
    color: o.color === undefined ? new Float32Array() : parseColor(o.color),
    density: within('density', o.density ?? 1, 0.1, 3),
    ms: within('ms', o.ms ?? 800, 0, 60_000),
  };
}

export function pushWind(e: Engine, w: Wind, ms: number): void {
  e.set_wind(Float64Array.from(w.bounds), w.columns, w.rows, w.east, w.north, w.color, w.density, ms);
}
