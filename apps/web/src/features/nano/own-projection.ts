import type { LngLat } from '@jafari/maps';

/** From the coordinates of a file to longitude and latitude; `null`: not on the Earth. */
export type Turned = (p: LngLat) => LngLat | null;

const DEG = 180 / Math.PI;
const whole: Turned = ([x, y]) => (Math.abs(x) <= 180.0001 && Math.abs(y) <= 90.0001 ? [Math.max(-180, Math.min(180, x)), Math.max(-90, Math.min(90, y))] : null);
const mercator: Turned = ([x, y]) => whole([(x / 6_378_137) * DEG, (2 * Math.atan(Math.exp(y / 6_378_137)) - Math.PI / 2) * DEG]);

/** The inverse transverse Mercator: J. P. Snyder, Map Projections — A Working Manual, USGS PP 1395, p. 63. Within a zone better than a centimetre. */
export function transverse(o: { a: number; f: number; k: number; lon: number; lat: number; x: number; y: number }): Turned {
  const e2 = o.f * (2 - o.f);
  const ep = e2 / (1 - e2);
  const arc = (lat: number) =>
    o.a * ((1 - e2 / 4 - (3 * e2 ** 2) / 64 - (5 * e2 ** 3) / 256) * lat - ((3 * e2) / 8 + (3 * e2 ** 2) / 32 + (45 * e2 ** 3) / 1024) * Math.sin(2 * lat) + ((15 * e2 ** 2) / 256 + (45 * e2 ** 3) / 1024) * Math.sin(4 * lat) - ((35 * e2 ** 3) / 3072) * Math.sin(6 * lat));
  const start = arc(o.lat / DEG);
  const e1 = (1 - Math.sqrt(1 - e2)) / (1 + Math.sqrt(1 - e2));
  return ([x, y]) => {
    const mu = (start + (y - o.y) / o.k) / (o.a * (1 - e2 / 4 - (3 * e2 ** 2) / 64 - (5 * e2 ** 3) / 256));
    const p = mu + ((3 * e1) / 2 - (27 * e1 ** 3) / 32) * Math.sin(2 * mu) + ((21 * e1 ** 2) / 16 - (55 * e1 ** 4) / 32) * Math.sin(4 * mu) + ((151 * e1 ** 3) / 96) * Math.sin(6 * mu) + ((1097 * e1 ** 4) / 512) * Math.sin(8 * mu);
    const c = ep * Math.cos(p) ** 2;
    const t = Math.tan(p) ** 2;
    const s = 1 - e2 * Math.sin(p) ** 2;
    const n = o.a / Math.sqrt(s);
    const r = (o.a * (1 - e2)) / s ** 1.5;
    const d = (x - o.x) / (n * o.k);
    // Farther than this from its middle line the series is of no use.
    if (!Number.isFinite(d) || Math.abs(d) > 0.35) return null;
    const lat = p - ((n * Math.tan(p)) / r) * (d ** 2 / 2 - ((5 + 3 * t + 10 * c - 4 * c ** 2 - 9 * ep) * d ** 4) / 24 + ((61 + 90 * t + 298 * c + 45 * t ** 2 - 252 * ep - 3 * c ** 2) * d ** 6) / 720);
    const lon = (d - ((1 + 2 * t + c) * d ** 3) / 6 + ((5 - 2 * c + 28 * t - 3 * c ** 2 + 8 * ep + 24 * t ** 2) * d ** 5) / 120) / Math.cos(p);
    return whole([o.lon + lon * DEG, lat * DEG]);
  };
}
const WGS = { a: 6_378_137, f: 1 / 298.257223563 };
const utm = (zone: number, south: boolean) => transverse({ ...WGS, k: 0.9996, lon: zone * 6 - 183, lat: 0, x: 500_000, y: south ? 10_000_000 : 0 });

/** Datums that lie on WGS 84 within a metre or two. The others are off by a hundred metres and more, and are not guessed at. */
const SAME = /W(?:orld_?\s?G(?:eodetic)?_?\s?S(?:ystem)?)?_?\s?(?:GS)?_?\s?(?:19)?84|WGS|ETRS|European_Terrestrial|North_American_(?:Datum_)?1983|NAD_?\s?(?:19)?83|GDA|ITRF|GCS_ITRF|SIRGAS|JGD|CGCS|China_Geodetic|NZGD_?\s?2000|QazTRF/i;

/** Of the text of a `.prj`, WKT 1; `code`: of EPSG, where it is known. `null`: it would not lie right. */
export function turnerOf(wkt: string, code = 0): Turned | null {
  if (code === 4326 || code === 4258 || code === 4269) return whole;
  if (code === 3857 || code === 900913 || code === 102100) return mercator;
  if (code > 32600 && code <= 32660) return utm(code - 32600, false);
  if (code > 32700 && code <= 32760) return utm(code - 32700, true);
  const datum = /DATUM\s*\[\s*"([^"]*)"/i.exec(wkt)?.[1] ?? /GEOGC(?:S|RS)\s*\[\s*"([^"]*)"/i.exec(wkt)?.[1] ?? '';
  if (!SAME.test(datum)) return null;
  if (!/PROJC(?:S|RS)\s*\[/i.test(wkt)) return /GEOGC(?:S|RS)\s*\[/i.test(wkt) ? whole : null;
  const method = /PROJECTION\s*\[\s*"([^"]*)"/i.exec(wkt)?.[1] ?? '';
  const get = (name: string) => {
    const m = new RegExp(`PARAMETER\\s*\\[\\s*"${name}"\\s*,\\s*(-?[\\d.eE+-]+)`, 'i').exec(wkt);
    return m ? Number(m[1]) : null;
  };
  // The unit of the projection stands last; feet are not read.
  const units = [...wkt.matchAll(/UNIT\s*\[\s*"([^"]*)"\s*,\s*([\d.eE+-]+)/gi)];
  if (!/^met(?:er|re)$/i.test(units.at(-1)?.[1] ?? '') || Number(units.at(-1)![2]) !== 1) return null;
  if (/Mercator_Auxiliary_Sphere|Popular_Visualisation/i.test(method) || (/^Mercator_1SP$/i.test(method) && /Pseudo-?Mercator|3857/i.test(wkt))) return mercator;
  if (!/^(?:Transverse_Mercator|Gauss_Kruger)$/i.test(method)) return null;
  const ball = /SPHEROID\s*\[\s*"[^"]*"\s*,\s*([\d.]+)\s*,\s*([\d.]+)/i.exec(wkt);
  if (!ball || !(Number(ball[2]) > 0)) return null;
  return transverse({ a: Number(ball[1]), f: 1 / Number(ball[2]), k: get('scale_factor') ?? 1, lon: get('central_meridian') ?? 0, lat: get('latitude_of_origin') ?? 0, x: get('false_easting') ?? 0, y: get('false_northing') ?? 0 });
}
