import type { LngLat } from '@jafari/maps';

/* A body is a sphere here, docs/MOON.md §1: latitudes are planetocentric, longitudes go to the east, −180…180. */
const rad = Math.PI / 180;
const turn = (lon: number) => ((((lon + 180) % 360) + 360) % 360) - 180;
const dot = (a: LngLat, b: LngLat) => {
  const [p, q] = [a[1] * rad, b[1] * rad];
  return Math.sin(p) * Math.sin(q) + Math.cos(p) * Math.cos(q) * Math.cos((b[0] - a[0]) * rad);
};

/** Radians between two places as seen from the middle of the body. */
export function angle(a: LngLat, b: LngLat): number {
  const h = Math.sin(((b[1] - a[1]) * rad) / 2) ** 2 + Math.cos(a[1] * rad) * Math.cos(b[1] * rad) * Math.sin(((b[0] - a[0]) * rad) / 2) ** 2;
  return 2 * Math.asin(Math.min(1, Math.sqrt(h)));
}
export const distance = (a: LngLat, b: LngLat, radius: number) => angle(a, b) * radius;

/** Degrees clockwise from the north. */
export function azimuth(from: LngLat, to: LngLat): number {
  const [p, q, d] = [from[1] * rad, to[1] * rad, (to[0] - from[0]) * rad];
  return (Math.atan2(Math.sin(d) * Math.cos(q), Math.cos(p) * Math.sin(q) - Math.sin(p) * Math.cos(q) * Math.cos(d)) / rad + 360) % 360;
}

/** The place `metres` away in the direction `bearing`. */
export function towards(from: LngLat, bearing: number, metres: number, radius: number): LngLat {
  const [p, a, d] = [from[1] * rad, bearing * rad, metres / radius];
  const lat = Math.asin(Math.max(-1, Math.min(1, Math.sin(p) * Math.cos(d) + Math.cos(p) * Math.sin(d) * Math.cos(a))));
  const lon = from[0] * rad + Math.atan2(Math.sin(a) * Math.sin(d) * Math.cos(p), Math.cos(d) - Math.sin(p) * Math.sin(lat));
  return [turn(lon / rad), lat / rad];
}

/** `n + 1` places along the great circle, both ends among them. */
export function between(a: LngLat, b: LngLat, n: number): LngLat[] {
  const d = angle(a, b);
  const s = Math.sin(d);
  if (s < 1e-9) return [a, b];
  const v = ([lon, lat]: LngLat) => [Math.cos(lat * rad) * Math.cos(lon * rad), Math.cos(lat * rad) * Math.sin(lon * rad), Math.sin(lat * rad)] as const;
  const [p, q] = [v(a), v(b)];
  return Array.from({ length: n + 1 }, (_, i) => {
    if (i === 0) return a;
    if (i === n) return b;
    const [k, l] = [Math.sin((1 - i / n) * d) / s, Math.sin((i / n) * d) / s];
    const [x, y, z] = [k * p[0] + l * q[0], k * p[1] + l * q[1], k * p[2] + l * q[2]];
    return [Math.atan2(y, x) / rad, Math.atan2(z, Math.hypot(x, y)) / rad];
  });
}
/** A line as it runs over the ground: the engine joins what it is given with straight lines of the map. */
export const curved = (line: readonly LngLat[]): LngLat[] => line.flatMap((b, i) => (i ? between(line[i - 1]!, b, Math.max(1, Math.ceil(angle(line[i - 1]!, b) / (2 * rad)))).slice(1) : [b]));
export const circle = (centre: LngLat, metres: number, radius: number): LngLat[] => Array.from({ length: 73 }, (_, i) => towards(centre, i * 5, metres, radius));

/** CSS pixels of the map to metres of the ground. Past the 70th degree the map turns to the frame of the pole, where nothing is stretched (docs/MOON.md §1). */
export const metresPerPixel = (lat: number, zoom: number, radius: number) => ((Math.abs(lat) > 72 ? 1 : Math.cos(lat * rad)) * 2 * Math.PI * radius) / (512 * 2 ** zoom);
/** The zoom at which so many metres take so many pixels. */
export const zoomFor = (metres: number, pixels: number, lat: number, radius: number) => Math.log2((metresPerPixel(lat, 0, radius) * pixels) / metres);

/* ---------------------------------------------------------------- the sky */

/** Degrees above the horizon and from the north of what stands over `under`, `far` radii of the body away; without it, endlessly far. */
export function skyAt(p: LngLat, under: LngLat, far = Infinity): { elevation: number; azimuth: number } {
  const c = Math.acos(Math.max(-1, Math.min(1, dot(p, under))));
  return { elevation: Math.atan2(Math.cos(c) - 1 / far, Math.sin(c)) / rad, azimuth: azimuth(p, under) };
}

/** Hours of the local solar day, 0…24: at 12 the Sun is on the meridian. */
export const solarTime = (lon: number, subsolar: LngLat) => (((12 + turn(lon - subsolar[0]) / 15) % 24) + 24) % 24;

/** How much of the disc is lit as seen from the Earth, and whether it grows. */
export function phaseOf(subsolar: LngLat, subearth: LngLat): { lit: number; waxing: boolean } {
  return { lit: (1 + dot(subsolar, subearth)) / 2, waxing: turn(subsolar[0] - subearth[0]) > 0 };
}
export type PhaseName = 'new' | 'waxingCrescent' | 'firstQuarter' | 'waxingGibbous' | 'full' | 'waningGibbous' | 'lastQuarter' | 'waningCrescent';
export function phaseName({ lit, waxing }: { lit: number; waxing: boolean }): PhaseName {
  if (lit < 0.02) return 'new';
  if (lit > 0.98) return 'full';
  if (Math.abs(lit - 0.5) < 0.04) return waxing ? 'firstQuarter' : 'lastQuarter';
  if (lit < 0.5) return waxing ? 'waxingCrescent' : 'waningCrescent';
  return waxing ? 'waxingGibbous' : 'waningGibbous';
}

/* ------------------------------------------------------------ coordinates */

/* С is both Russian and Kazakh north; О is Kazakh south, Ш and Б are Kazakh east and west. */
const LAT = String.raw`(?:n|s|[сю](?:\s*\.?\s*ш\.?)?|[со]\s*\.?\s*е\.?|о)`;
const LON = String.raw`(?:e|w|[вз](?:\s*\.?\s*д\.?)?|[шб]\s*\.?\s*б\.?|ш|б)`;
const NUMBERS = String.raw`([-+]?\d[\d.,\s°'"]*?)`;
const GAP = String.raw`[\s,;]*`;
const FORMS = [
  [new RegExp(`^${NUMBERS}${GAP}(${LAT})${GAP}${NUMBERS}${GAP}(${LON})$`), [1, 2, 3, 4]],
  [new RegExp(`^${NUMBERS}${GAP}(${LON})${GAP}${NUMBERS}${GAP}(${LAT})$`), [3, 4, 1, 2]],
  [new RegExp(`^(${LAT})${GAP}${NUMBERS}${GAP}(${LON})${GAP}${NUMBERS}$`), [2, 1, 4, 3]],
  [new RegExp(`^(${LON})${GAP}${NUMBERS}${GAP}(${LAT})${GAP}${NUMBERS}$`), [4, 3, 2, 1]],
] as const;
const PLAIN = [/^([-+]?\d{1,3}(?:[.,]\d+)?)(?:\s*[,;]\s*|\s+)([-+]?\d{1,3}(?:[.,]\d+)?)$/, /^([-+]?\d{1,3}\s*°[^°]*?)[\s,;]+([-+]?\d{1,3}\s*°[^°]*)$/];

/** "20", "20.19", "20,19", "20° 11′ 24″", "20 11 24". */
function degrees(text: string): number | null {
  const parts = text.replace(/[°'"]/g, ' ').replace(/(\d),(?=\d)/g, '$1.').replace(/[,\s]+$/, '').trim().split(/\s+/);
  const n = parts.map(Number);
  if (!n.length || n.length > 3 || !n.every(Number.isFinite)) return null;
  const [d, m = 0, s = 0] = n as [number, number?, number?];
  // A part of a degree in both ways at once is a slip of the pen.
  if (n.slice(0, -1).some((v) => !Number.isInteger(v)) || m < 0 || m >= 60 || s < 0 || s >= 60) return null;
  return (parts[0]!.startsWith('-') ? -1 : 1) * (Math.abs(d) + m / 60 + s / 3600);
}

/** A place written by hand: latitude first unless the letters say otherwise. Longitudes of 0…360 are taken as well. */
export function parsePlace(raw: string): LngLat | null {
  const text = raw.trim().toLowerCase().replace(/[−–—]/g, '-').replace(/[º˚]/g, '°').replace(/''|[″”“]/g, '"').replace(/[′’‘`]/g, "'");
  if (text.length > 80) return null;
  let [lat, lon]: [number | null, number | null] = [null, null];
  for (const [form, [a, b, c, d]] of FORMS) {
    const m = form.exec(text);
    if (!m) continue;
    // "−20 S" says the same thing twice, or the opposite.
    if (/^[-+]/.test(m[a]!) || /^[-+]/.test(m[c]!)) return null;
    lat = degrees(m[a]!);
    lon = degrees(m[c]!);
    if (lat !== null && /^(?:s|ю|о)/.test(m[b]!)) lat = -lat;
    if (lon !== null && /^(?:w|з|б)/.test(m[d]!)) lon = -lon;
    if (lat !== null && lon !== null) break;
  }
  if (lat === null || lon === null)
    for (const form of PLAIN) {
      const m = form.exec(text);
      if (!m) continue;
      lat = degrees(m[1]!);
      lon = degrees(m[2]!);
      break;
    }
  if (lat === null || lon === null || Math.abs(lat) > 90 || lon < -180 || lon > 360) return null;
  return [turn(lon) || 0, lat || 0];
}
