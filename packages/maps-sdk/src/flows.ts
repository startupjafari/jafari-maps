import { amount, edge, numbers, paint, place, rank, within } from './checks.js';
import type { Engine } from './engine.js';
import type { FlowOverlay } from './types.js';

export interface FlatFlows {
  type: 'flows';
  coords: Float64Array;
  ends: Uint32Array;
  arc: boolean;
  height: number;
  widths: Float32Array;
  colors: Uint8Array;
  speeds: Float32Array;
  outlineColor: Float32Array;
  outline: number;
  order: number;
}

const LINES = 10_000;
const POINTS = 200_000;

export function checkFlows(o: FlowOverlay): FlatFlows {
  const lines = o.coordinates;
  const n = amount('Lines of flows', lines.length, LINES);
  const coords = new Float64Array(amount('Points of flows', lines.reduce((s, l) => s + l.length, 0), POINTS) * 2);
  const ends = new Uint32Array(n);
  let at = 0;
  lines.forEach((line, i) => {
    for (const p of line) {
      place(coords, at * 2, p);
      at++;
    }
    ends[i] = at;
  });
  return {
    type: 'flows',
    coords,
    ends,
    arc: o.arc ?? false,
    height: within('height', o.height ?? 0.2, 0, 1),
    widths: numbers('widths', o.widths, n, 3, 0, 64),
    colors: paint('colors', o.colors, n, o.color, o.opacity),
    speeds: numbers('speeds', o.speeds, n, within('speed', o.speed ?? 40, 0, 1000), 0, 1000),
    ...edge(o),
    order: rank(o.order),
  };
}

export function pushFlows(e: Engine, id: string, o: FlatFlows): void {
  e.set_flows(id, o.coords, o.ends, o.arc, o.height, o.widths, o.colors, o.speeds, o.outlineColor, o.outline, o.order);
}
