import { amount, numbers, place, rank, within } from './checks.js';
import { parseColor } from './color.js';
import type { Engine } from './engine.js';
import { joined } from './hexes.js';
import type { HeatOverlay } from './types.js';

export interface FlatHeat {
  type: 'heat';
  coords: Float64Array;
  /** With a space between them; instead of `coords`. */
  cells: string;
  weights: Float32Array;
  radius: number;
  ramp: Float32Array;
  order: number;
}

const MOST = 200_000;

export function checkHeat(o: HeatOverlay): FlatHeat {
  if (!o.coordinates === !o.cells) throw new TypeError('Heat needs either coordinates or cells');
  const n = amount('Points of heat', (o.coordinates ?? o.cells!).length, MOST);
  const coords = new Float64Array(o.coordinates ? n * 2 : 0);
  o.coordinates?.forEach((p, i) => place(coords, i * 2, p));
  if (!(o.ramp?.length >= 2 && o.ramp.length <= 16)) throw new TypeError('A ramp has 2 to 16 colours');
  return {
    type: 'heat',
    coords,
    cells: joined(o.cells ?? []),
    weights: o.weights ? numbers('weights', o.weights, n, 1, 0, 1e30) : new Float32Array(),
    radius: within('radius', o.radius ?? 30, 1, 512),
    ramp: Float32Array.from(o.ramp.flatMap((c) => [...parseColor(c, o.opacity)])),
    order: rank(o.order),
  };
}

export function pushHeat(e: Engine, id: string, o: FlatHeat): void {
  e.set_heat(id, o.coords, o.cells, o.weights, o.radius, o.ramp, o.order);
}
