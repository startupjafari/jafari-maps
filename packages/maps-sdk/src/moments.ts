import { amount, numbers, paint, place, rank, within } from './checks.js';
import type { Engine } from './engine.js';
import type { EventsOverlay } from './types.js';

export interface FlatEvents {
  type: 'events';
  coords: Float64Array;
  /** Seconds from `from`: the engine has numbers of 32 bits for them. */
  times: Float32Array;
  from: number;
  widths: Float32Array;
  waves: Float32Array;
  colors: Uint8Array;
  order: number;
}
/** What `setOverlayTime` has said, in the units of the engine. */
export interface FlatMoment {
  at: number;
  flare: number;
  rest: number;
}

const MOST = 200_000;
/** 1970 and the far future: a mistake of units is found and not drawn. */
const LATEST = 8.64e15;

export function checkEvents(o: EventsOverlay): FlatEvents {
  const n = amount('Events', o.coordinates.length, MOST);
  if (o.times?.length !== n) throw new TypeError(`times has ${o.times?.length ?? 'no'} entries for ${n}`);
  const coords = new Float64Array(n * 2);
  o.coordinates.forEach((p, i) => place(coords, i * 2, p));
  let from = Infinity;
  for (const t of o.times) from = Math.min(from, within('An entry of times', t, -LATEST, LATEST));
  if (!n) from = 0;
  return {
    type: 'events',
    coords,
    times: Float32Array.from(o.times, (t) => (t - from) / 1000),
    from,
    widths: numbers('widths', o.widths, n, within('width', o.width ?? 6, 0, 256), 0, 256),
    waves: numbers('waves', o.waves, n, 0, 0, 256),
    colors: paint('colors', o.colors, n, o.color, o.opacity),
    order: rank(o.order),
  };
}

export function checkMoment(at: number, o: { flare?: number; rest?: number } = {}): FlatMoment {
  return { at: within('The time', at, -LATEST, LATEST), flare: within('flare', o.flare ?? 3_600_000, 1, LATEST), rest: within('rest', o.rest ?? 0.55, 0, 1) };
}

export function pushEvents(e: Engine, id: string, o: FlatEvents): void {
  e.set_moments(id, o.coords, o.times, o.widths, o.waves, o.colors, o.order);
}
export function pushMoment(e: Engine, id: string, o: FlatEvents, m: FlatMoment): void {
  e.show_moment(id, (m.at - o.from) / 1000, m.flare / 1000, m.rest);
}
