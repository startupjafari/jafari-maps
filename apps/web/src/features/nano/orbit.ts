import type { LngLat, SatelliteOrbit } from '@jafari/maps';

const MU = 398600.4418;
const EARTH = 6378.137;
const J2 = 1.08262668e-3;
const RAD = Math.PI / 180;

/** The point of the Earth under a satellite, `at` in seconds since 1970. The slow turns of a low orbit are counted, the finer ones are not: a few tens of kilometres within a day of the elements. */
export function groundTrack(o: Omit<SatelliteOrbit, 'color' | 'large'>, at: number): LngLat {
  const n = (o.motion * 2 * Math.PI) / 86_400;
  const a = Math.cbrt(MU / (n * n));
  const dt = at - o.epoch;
  const [i, e] = [o.inclination * RAD, o.eccentricity];
  const k = (1.5 * J2 * (EARTH / (a * (1 - e * e))) ** 2) * n;
  const node = o.node * RAD - k * Math.cos(i) * dt;
  const perigee = o.perigee * RAD + k * (2 - 2.5 * Math.sin(i) ** 2) * dt;
  const mean = o.anomaly * RAD + n * dt;
  let E = mean;
  for (let j = 0; j < 8; j++) E -= (E - e * Math.sin(E) - mean) / (1 - e * Math.cos(E));
  const v = 2 * Math.atan2(Math.sqrt(1 + e) * Math.sin(E / 2), Math.sqrt(1 - e) * Math.cos(E / 2));
  const u = perigee + v;
  const lat = Math.asin(Math.sin(i) * Math.sin(u));
  const along = node + Math.atan2(Math.cos(i) * Math.sin(u), Math.cos(u));
  // Greenwich sidereal time.
  const days = at / 86_400 + 2440587.5 - 2451545;
  const turned = (280.46061837 + 360.98564736629 * days) * RAD;
  const lon = ((((along - turned) / RAD) % 360) + 540) % 360 - 180;
  return [lon, lat / RAD];
}
