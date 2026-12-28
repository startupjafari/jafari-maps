import type { Bounds, LngLat } from '@jafari/maps';

/* The same formulas as crates/geocore/src/geodesy.rs, so the ruler and the
 * server agree. WGS84. */
const A = 6_378_137;
const F = 1 / 298.257223563;
const R = 6_371_008.8;
const rad = Math.PI / 180;

export function haversine(a: LngLat, b: LngLat): number {
  const la = a[1] * rad;
  const lb = b[1] * rad;
  const h = Math.sin((lb - la) / 2) ** 2 + Math.cos(la) * Math.cos(lb) * Math.sin(((b[0] - a[0]) * rad) / 2) ** 2;
  return 2 * R * Math.asin(Math.min(1, Math.sqrt(h)));
}

/** Vincenty inverse; the great circle where the iteration diverges (near antipodes). */
export function distance(a: LngLat, b: LngLat): number {
  if (a[0] === b[0] && a[1] === b[1]) return 0;
  const pb = A * (1 - F);
  const l = (b[0] - a[0]) * rad;
  const u1 = Math.atan((1 - F) * Math.tan(a[1] * rad));
  const u2 = Math.atan((1 - F) * Math.tan(b[1] * rad));
  const [su1, cu1, su2, cu2] = [Math.sin(u1), Math.cos(u1), Math.sin(u2), Math.cos(u2)];
  let lam = l;
  for (let i = 0; i < 100; i++) {
    const [sl, cl] = [Math.sin(lam), Math.cos(lam)];
    const ss = Math.hypot(cu2 * sl, cu1 * su2 - su1 * cu2 * cl);
    if (ss === 0) return 0;
    const cs = su1 * su2 + cu1 * cu2 * cl;
    const sigma = Math.atan2(ss, cs);
    const sa = (cu1 * cu2 * sl) / ss;
    const c2a = 1 - sa * sa;
    const c2sm = c2a === 0 ? 0 : cs - (2 * su1 * su2) / c2a;
    const c = (F / 16) * c2a * (4 + F * (4 - 3 * c2a));
    const prev = lam;
    lam = l + (1 - c) * F * sa * (sigma + c * ss * (c2sm + c * cs * (-1 + 2 * c2sm * c2sm)));
    if (Math.abs(lam - prev) < 1e-12) {
      const u = (c2a * (A * A - pb * pb)) / (pb * pb);
      const ka = 1 + (u / 16384) * (4096 + u * (-768 + u * (320 - 175 * u)));
      const kb = (u / 1024) * (256 + u * (-128 + u * (74 - 47 * u)));
      const ds =
        kb *
        ss *
        (c2sm +
          (kb / 4) *
            (cs * (-1 + 2 * c2sm * c2sm) - (kb / 6) * c2sm * (-3 + 4 * ss * ss) * (-3 + 4 * c2sm * c2sm)));
      return pb * ka * (sigma - ds);
    }
  }
  return haversine(a, b);
}

export const lineLength = (line: readonly LngLat[]) => line.reduce((s, p, i) => (i ? s + distance(line[i - 1]!, p) : 0), 0);

/** Square metres on the equal-area (authalic) sphere of WGS84. */
export function ringArea(ring: readonly LngLat[]): number {
  if (ring.length < 3) return 0;
  const e2 = F * (2 - F);
  const e = Math.sqrt(e2);
  const q = (s: number) => (1 - e2) * (s / (1 - e2 * s * s) - Math.log((1 - e * s) / (1 + e * s)) / (2 * e));
  const qp = q(1);
  let sum = 0;
  ring.forEach((a, i) => {
    const b = ring[(i + 1) % ring.length]!;
    let d = b[0] - a[0];
    if (d > 180) d -= 360;
    if (d < -180) d += 360;
    sum += (d * rad * (q(Math.sin(a[1] * rad)) + q(Math.sin(b[1] * rad)))) / qp / 2;
  });
  return Math.abs((sum * A * A * qp) / 2);
}

/** Do two sides of the closed ring cross? Area has no meaning then. */
export function selfIntersects(ring: readonly LngLat[]): boolean {
  const n = ring.length;
  const side = (a: LngLat, b: LngLat, c: LngLat) => Math.sign((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]));
  for (let i = 0; i < n; i++)
    for (let j = i + 2; j < n; j++) {
      if (i === 0 && j === n - 1) continue;
      const [a, b, c, d] = [ring[i]!, ring[i + 1]!, ring[j]!, ring[(j + 1) % n]!];
      if (side(a, b, c) * side(a, b, d) < 0 && side(c, d, a) * side(c, d, b) < 0) return true;
    }
  return false;
}

/** Points along the great circle, so a long measured line is drawn where it runs. */
export function densify(line: readonly LngLat[], step = 50_000): LngLat[] {
  const out: LngLat[] = [];
  line.forEach((b, i) => {
    const a = line[i - 1];
    if (a) {
      const d = haversine(a, b) / R;
      const n = Math.min(256, Math.ceil((d * R) / step));
      const v = ([lon, lat]: LngLat) => [Math.cos(lat * rad) * Math.cos(lon * rad), Math.cos(lat * rad) * Math.sin(lon * rad), Math.sin(lat * rad)];
      const [va, vb] = [v(a), v(b)];
      for (let k = 1; k < n; k++) {
        const s = Math.sin(d);
        if (s < 1e-9) break;
        const [p, r] = [Math.sin((1 - k / n) * d) / s, Math.sin((k / n) * d) / s];
        const [x, y, z] = [0, 1, 2].map((m) => p * va[m]! + r * vb[m]!) as [number, number, number];
        out.push([Math.atan2(y, x) / rad, Math.atan2(z, Math.hypot(x, y)) / rad]);
      }
    }
    out.push(b);
  });
  return out;
}

export function boundsOf(points: Iterable<LngLat>): Bounds | null {
  let b: Bounds | null = null;
  for (const [x, y] of points) b = b ? [Math.min(b[0], x), Math.min(b[1], y), Math.max(b[2], x), Math.max(b[3], y)] : [x, y, x, y];
  return b;
}

/** East may be more than 180: such a box goes over the 180th meridian. */
export const inBounds = ([x, y]: LngLat, b: Bounds) => x + Math.ceil((b[0] - x) / 360) * 360 <= b[2] && y >= b[1] && y <= b[3];

/** The same box with its west on the earth, once round at most. */
export function onEarth([w, s, e, n]: Bounds): Bounds {
  if (e - w >= 360) return [-180, s, 180, n];
  const turn = Math.floor((w + 180) / 360) * 360;
  return [w - turn, s, e - turn, n];
}

/** The box of what is seen around `centre`: points come from the map as -180..180, whichever side of the 180th meridian they are on. */
export function seen(points: readonly LngLat[], [centre]: LngLat): Bounds {
  const xs = points.map(([x]) => centre + ((((x - centre + 180) % 360) + 360) % 360) - 180);
  const ys = points.map((p) => p[1]);
  return onEarth([Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)]);
}

/** What the server is asked for: a box over the 180th meridian is two. */
export function halves(b: Bounds): Bounds[] {
  const [w, s, e, n] = onEarth(b);
  return e > 180 ? [[w, s, 180, n], [-180, s, e - 360, n]] : [[w, s, e, n]];
}

/** The edge of the Mercator square. The engine counts the scale beyond it as on it. */
const EDGE = 85.0511287798066;
const inSquare = (lat: number) => Math.max(-EDGE, Math.min(EDGE, lat));

/** Metres in one CSS pixel: a 512 px tile spans the world at zoom 0. */
export const metresPerPixel = (lat: number, zoom: number) => (Math.cos(inSquare(lat) * rad) * 2 * Math.PI * A) / (512 * 2 ** zoom);

/** The longest 1-2-5 length that fits into `max` pixels. */
export function scaleBar(lat: number, zoom: number, max: number): { metres: number; px: number } {
  const mpp = metresPerPixel(lat, zoom);
  const limit = mpp * max;
  const pow = 10 ** Math.floor(Math.log10(limit));
  const metres = ([5, 2, 1].find((k) => k * pow <= limit) ?? 1) * pow;
  return { metres, px: metres / mpp };
}

export const formatCoords = ([lon, lat]: LngLat, digits = 5) => `${lat.toFixed(digits)}, ${lon.toFixed(digits)}`;

/** "43.238, 76.889", "43.238 76.889", with an optional N/S/E/W. Latitude first, as people write it. */
export function parseCoords(text: string): LngLat | null {
  const m = /^\s*([NS])?\s*(-?\d{1,2}(?:[.,]\d+)?)\s*°?\s*([NS])?\s*[,;\s]\s*([EW])?\s*(-?\d{1,3}(?:[.,]\d+)?)\s*°?\s*([EW])?\s*$/i.exec(text);
  // Two bare integers are more likely a house number than a point.
  if (!m || !/[.,]\d/.test(m[2]! + m[5]!)) return null;
  const num = (s: string, neg: string | undefined, sign: string) => Number(s.replace(',', '.')) * (neg?.toUpperCase() === sign ? -1 : 1);
  const lat = num(m[2]!, m[1] ?? m[3], 'S');
  const lon = num(m[5]!, m[4] ?? m[6], 'W');
  return Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? [lon, lat] : null;
}

/** The camera centre that puts `p` at `[dx, dy]` px from the middle of the map (Mercator, map turned by `bearing`). */
export function centreFor(p: LngLat, zoom: number, bearing: number, [dx, dy]: readonly [number, number]): LngLat {
  // Around a pole the map is no Mercator, and a shift counted in it would go astray.
  if (Math.abs(p[1]) > EDGE) return p;
  const world = 512 * 2 ** zoom;
  const a = (bearing * Math.PI) / 180;
  const x = (p[0] + 180) / 360 - (dx * Math.cos(a) - dy * Math.sin(a)) / world;
  const y = 0.5 - Math.asinh(Math.tan((p[1] * Math.PI) / 180)) / (2 * Math.PI) - (dx * Math.sin(a) + dy * Math.cos(a)) / world;
  return [((((x * 360) % 360) + 360) % 360) - 180, (Math.atan(Math.sinh((0.5 - y) * 2 * Math.PI)) * 180) / Math.PI];
}

/** The zoom at which the box, seen on a map turned by `bearing`, is as large as this many pixels: `View::fit` of the engine. */
export function zoomFor([w, s, e, n]: Bounds, width: number, height: number, bearing = 0): number {
  const y = (lat: number) => Math.asinh(Math.tan(inSquare(lat) * rad)) / (2 * Math.PI);
  const [bx, by] = [(e - w) / 360, y(n) - y(s)];
  const [sin, cos] = [Math.abs(Math.sin(bearing * rad)), Math.abs(Math.cos(bearing * rad))];
  return Math.log2(Math.min(Math.max(32, width) / (bx * cos + by * sin), Math.max(32, height) / (bx * sin + by * cos)) / 512);
}
