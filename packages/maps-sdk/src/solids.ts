import { amount, numbers, paint, place, rank } from './checks.js';
import type { Engine } from './engine.js';
import type { SolidOverlay } from './types.js';

export interface FlatSolid {
  type: 'solid';
  coords: Float64Array;
  heights: Float32Array;
  colors: Uint8Array;
  order: number;
}

const MOST = 200_000;

export function checkSolid(o: SolidOverlay): FlatSolid {
  const corners = o.coordinates.length;
  if (corners % 3) throw new TypeError('A triangle has three corners');
  const n = amount('Triangles', corners / 3, MOST);
  if (!o.heights) throw new TypeError('A solid needs heights');
  const coords = new Float64Array(corners * 2);
  o.coordinates.forEach((p, i) => place(coords, i * 2, p));
  return { type: 'solid', coords, heights: numbers('heights', o.heights, corners, 0, 0, 1e5), colors: paint('colors', o.colors, n, o.color, o.opacity), order: rank(o.order) };
}

export function pushSolid(e: Engine, id: string, o: FlatSolid): void {
  e.set_solids(id, o.coords, o.heights, o.colors, o.order);
}
