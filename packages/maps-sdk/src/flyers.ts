import { amount, paint } from './checks.js';
import type { Engine } from './engine.js';
import type { AircraftFix, FlyerRef, SatelliteOrbit, ShipFix } from './types.js';

export interface FlatFlyers {
  satellites: { numbers: Float64Array; colors: Uint8Array } | null;
  aircraft: { numbers: Float64Array; colors: Uint8Array } | null;
  ships: { numbers: Float64Array; colors: Uint8Array } | null;
  chosen: FlyerRef | null;
}

const MOST = 60_000;

/** A row with a number that is none is left out: the lists come from others, and one of them must not hide the rest. */
function flat<T extends { color: string; key: number }>(name: string, list: readonly T[], row: (x: T) => number[]) {
  amount(name, list.length, MOST);
  const good: { row: number[]; color: string }[] = [];
  for (const x of list) {
    const r = row(x);
    if (r.every(Number.isFinite) && Number.isInteger(x.key) && x.key >= 0 && x.key < 2 ** 32) good.push({ row: r, color: x.color });
  }
  return { numbers: Float64Array.from(good.flatMap((g) => g.row)), colors: paint('colors', good.map((g) => g.color), good.length, '#ffffff') };
}

export const flatSatellites = (list: readonly SatelliteOrbit[]) =>
  flat('Satellites', list, (s) => [s.key, s.epoch, s.motion, s.eccentricity, s.inclination, s.node, s.perigee, s.anomaly, s.drag, s.large ? 1 : 0]);

export const flatAircraft = (list: readonly AircraftFix[]) =>
  flat('Aircraft', list, (a) => [a.key, a.time, a.position[0], a.position[1], a.altitude, a.speed, a.course, a.climb]);

export const flatShips = (list: readonly ShipFix[]) =>
  flat('Ships', list, (s) => [s.key, s.time, s.position[0], s.position[1], s.speed, s.course ?? -1, s.heading ?? -1]);

/** In the order of the numbers of the engine. */
export const KINDS = ['satellite', 'aircraft', 'ship'] as const;
export const kindOf = (f: FlyerRef | null) => (f === null ? 255 : KINDS.indexOf(f.kind));

export function pushFlyers(e: Engine, f: FlatFlyers): void {
  if (f.satellites) e.set_satellites(f.satellites.numbers, f.satellites.colors);
  if (f.aircraft) e.set_aircraft(f.aircraft.numbers, f.aircraft.colors);
  if (f.ships) e.set_ships(f.ships.numbers, f.ships.colors);
  if (f.chosen) e.choose_flyer(kindOf(f.chosen), f.chosen.key);
}
