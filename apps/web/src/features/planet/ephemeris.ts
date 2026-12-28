import type { LngLat } from '@jafari/maps';

interface Steps {
  /** ms, of the first row. */
  start: number;
  step: number;
}
/** A spacecraft: km from the middle of the body, x to 0° and y to 90° east, z to the north pole. */
export interface Orbit extends Steps {
  xyz: readonly (readonly number[])[];
}
/** Places over the ground at even steps of time, as `ephemeris.json` has them. The first and the last row only serve to read between the others. */
export interface Track extends Steps {
  lon: readonly number[];
  lat: readonly number[];
  /** Beside every place: how far or how high, km. */
  km: readonly number[] | null;
}

/** Cubic through four even samples, `f` of the way from the second to the third: `cubic` of crates/planet/src/ephemeris.rs. */
const cubic = (y: readonly number[], f: number) => {
  const [a, b, c] = [f + 1, f - 1, f - 2];
  return ((-f * b * c) / 6) * y[0]! + ((a * b * c) / 2) * y[1]! - ((a * f * c) / 2) * y[2]! + ((a * f * b) / 6) * y[3]!;
};
const turn = (v: number) => ((((v + 180) % 360) + 360) % 360) - 180;

const rows = (t: Track | Orbit) => ('xyz' in t ? t.xyz[0]!.length : t.lon.length);
export const since = (t: Track | Orbit) => t.start + t.step;
export const until = (t: Track | Orbit) => t.start + (rows(t) - 2) * t.step;

/** Reads a column at the moment; `null` where the table says nothing: it is never continued by guess. */
function reader(t: Track | Orbit, at: number) {
  const x = (at - t.start) / t.step;
  const n = rows(t);
  if (n < 4 || !(x >= 1 && x <= n - 2)) return null;
  const i = Math.min(Math.floor(x), n - 3);
  return (y: readonly number[], round = false) => {
    const four = y.slice(i - 1, i + 3);
    if (round) for (let k = 1; k < 4; k++) four[k] = four[k - 1]! + turn(four[k]! - four[k - 1]!);
    return cubic(four, x - i);
  };
}

export function placeAt(t: Track, at: number): { position: LngLat; km: number | null } | null {
  const read = reader(t, at);
  return read && { position: [turn(read(t.lon, true)), Math.max(-90, Math.min(90, read(t.lat)))], km: t.km && read(t.km) };
}

/** What a spacecraft flies over and how high above the sphere, km. */
export function craftAt(t: Orbit, at: number, radius: number): { position: LngLat; km: number } | null {
  const read = reader(t, at);
  if (!read) return null;
  const [x, y, z] = t.xyz.map((c) => read(c)) as [number, number, number];
  return { position: [(Math.atan2(y, x) * 180) / Math.PI, (Math.atan2(z, Math.hypot(x, y)) * 180) / Math.PI], km: Math.hypot(x, y, z) - radius / 1000 };
}
