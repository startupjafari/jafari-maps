import type { LngLat } from '@jafari/maps';

/* Distances between many objects and many events: a grid in space instead of every pair. A cube of the grid knows neither poles nor the 180th meridian. */

const RADIUS = 6371.0088;
const RAD = Math.PI / 180;
/** Of the unit sphere: the straight way between two points that lie `km` apart on the ground. */
const chord = (km: number) => 2 * Math.sin(Math.min(Math.PI / 2, km / RADIUS / 2));
const arc = (c: number) => 2 * Math.asin(Math.min(1, c / 2)) * RADIUS;

/** x, y, z of every point one after another. */
function onSphere(points: readonly LngLat[]): Float64Array {
  const out = new Float64Array(points.length * 3);
  points.forEach(([lon, lat], i) => {
    const c = Math.cos(lat * RAD);
    out[3 * i] = c * Math.cos(lon * RAD);
    out[3 * i + 1] = c * Math.sin(lon * RAD);
    out[3 * i + 2] = Math.sin(lat * RAD);
  });
  return out;
}

export interface Near {
  /** Which of the objects, and which of the events is the nearest to it. */
  object: number;
  event: number;
  km: number;
  /** Events within the distance. */
  n: number;
}
/** For every object that has events within `km`: the nearest one and how many there are. */
export function near(objects: readonly LngLat[], events: readonly LngLat[], km: number): Near[] {
  if (!objects.length || !events.length) return [];
  const [a, b] = [onSphere(objects), onSphere(events)];
  const most = chord(km);
  const [limit, side] = [most * most, Math.max(most, 1e-4)];
  const across = Math.ceil(2 / side) + 3;
  const cell = (v: number) => Math.floor((v + 1) / side) + 1;
  const cells = new Map<number, number[]>();
  for (let i = 0; i < events.length; i++) {
    const key = (cell(b[3 * i]!) * across + cell(b[3 * i + 1]!)) * across + cell(b[3 * i + 2]!);
    const list = cells.get(key);
    if (list) list.push(i);
    else cells.set(key, [i]);
  }
  const out: Near[] = [];
  for (let o = 0; o < objects.length; o++) {
    const [x, y, z] = [a[3 * o]!, a[3 * o + 1]!, a[3 * o + 2]!];
    const [cx, cy, cz] = [cell(x), cell(y), cell(z)];
    let [best, event, n] = [Infinity, -1, 0];
    for (let i = cx - 1; i <= cx + 1; i++)
      for (let j = cy - 1; j <= cy + 1; j++)
        for (let k = cz - 1; k <= cz + 1; k++)
          for (const e of cells.get((i * across + j) * across + k) ?? []) {
            const [dx, dy, dz] = [b[3 * e]! - x, b[3 * e + 1]! - y, b[3 * e + 2]! - z];
            const d = dx * dx + dy * dy + dz * dz;
            if (d > limit) continue;
            n++;
            if (d < best) [best, event] = [d, e];
          }
    if (n) out.push({ object: o, event, km: arc(Math.sqrt(best)), n });
  }
  return out;
}

/** An object may be a line or an area: then its points are asked about, and the nearest of them counts. `of`: whose each point is. */
export function byOwner(list: readonly Near[], of: readonly number[]): Near[] {
  const out = new Map<number, Near>();
  for (const h of list) {
    const object = of[h.object]!;
    const old = out.get(object);
    if (!old || h.km < old.km) out.set(object, { ...h, object, n: Math.max(h.n, old?.n ?? 0) });
    else old.n = Math.max(old.n, h.n);
  }
  return [...out.values()];
}

/** Where to look from, degrees clockwise from the north. */
export function bearing([a, b]: LngLat, [c, d]: LngLat): number {
  const x = Math.sin((c - a) * RAD) * Math.cos(d * RAD);
  const y = Math.cos(b * RAD) * Math.sin(d * RAD) - Math.sin(b * RAD) * Math.cos(d * RAD) * Math.cos((c - a) * RAD);
  return (Math.atan2(x, y) / RAD + 360) % 360;
}
/** The point so far away in that direction. */
export function away([lon, lat]: LngLat, km: number, to: number): LngLat {
  const [d, p, t] = [km / RADIUS, lat * RAD, to * RAD];
  const q = Math.asin(Math.sin(p) * Math.cos(d) + Math.cos(p) * Math.sin(d) * Math.cos(t));
  const l = lon + Math.atan2(Math.sin(t) * Math.sin(d) * Math.cos(p), Math.cos(d) - Math.sin(p) * Math.sin(q)) / RAD;
  return [((l + 540) % 360) - 180, q / RAD];
}

/** Radii of strong wind in the four quarters, km: north-east, south-east, south-west, north-west. */
export type Gale = readonly [number, number, number, number];
/** `241/204/148/241`, as the source of the storms writes it. */
export function readGale(v: unknown): Gale | null {
  const list = typeof v === 'string' ? v.split('/').map(Number) : [];
  return list.length === 4 && list.every((x) => Number.isFinite(x) && x >= 0) && list.some((x) => x > 0) ? (list as unknown as Gale) : null;
}
export const reachTo = (g: Gale, centre: LngLat, p: LngLat) => g[Math.floor(bearing(centre, p) / 90) % 4]!;
/** The same as a ring to be drawn. */
export const galeRing = (g: Gale, centre: LngLat): LngLat[] => g.flatMap((km, q) => Array.from({ length: 16 }, (_, i) => away(centre, km, q * 90 + i * 6)));

/** A square of whole degrees over all points with `km` around them, so that it tells nothing of a single one. Everything once it comes near a pole or the 180th meridian. */
export function boxAround(points: readonly LngLat[], km: number): [number, number, number, number] {
  let [w, s, e, n] = [180, 90, -180, -90];
  for (const [x, y] of points) [w, s, e, n] = [Math.min(w, x), Math.min(s, y), Math.max(e, x), Math.max(n, y)];
  const dy = km / 111;
  [s, n] = [Math.floor(s - dy), Math.ceil(n + dy)];
  const high = Math.max(Math.abs(s), Math.abs(n));
  if (high >= 85) return [-180, Math.max(-90, s), 180, Math.min(90, n)];
  const dx = dy / Math.cos(high * RAD);
  [w, e] = [Math.floor(w - dx), Math.ceil(e + dx)];
  return w < -180 || e > 180 ? [-180, s, 180, n] : [w, s, e, n];
}
