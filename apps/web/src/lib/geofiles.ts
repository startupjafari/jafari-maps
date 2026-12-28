import type { LngLat } from '@jafari/maps';

/* Import and export of GeoJSON, GPX and KML. A file is untrusted input: size,
 * element count and nesting are limited, a DOCTYPE is refused (no entities), and
 * only text is ever taken out of it. KML styles and descriptions are not read. */

export type Geometry =
  | { type: 'Point'; coordinates: LngLat }
  | { type: 'LineString'; coordinates: LngLat[] }
  | { type: 'Polygon'; coordinates: LngLat[][] };
export interface Feature {
  type: 'Feature';
  /** Besides the name only numbers of a GeoJSON are kept: features/analytics shows them as flows. */
  properties: { name?: string; readonly [number: string]: string | number | undefined };
  geometry: Geometry;
}
export interface FeatureCollection {
  type: 'FeatureCollection';
  features: Feature[];
}

export const LIMITS = { bytes: 8 * 1024 * 1024, features: 20_000, points: 200_000, name: 200, depth: 16, numbers: 32, key: 64 };

export type FileProblem = 'too_big' | 'too_many' | 'format' | 'broken' | 'empty' | 'coordinates';
export class FileError extends Error {
  constructor(readonly code: FileProblem) {
    super(code);
  }
}

interface About {
  name?: unknown;
  numbers?: Record<string, number>;
}
/** Of how the thing looks, simplestyle-spec 1.1: written anew with the layer. */
const LOOKS = new Set(['name', 'stroke-width', 'stroke-opacity', 'fill-opacity']);
function aboutOf(p: Record<string, unknown> | null | undefined): About {
  const numbers = Object.entries(p ?? {}).filter((e): e is [string, number] => typeof e[1] === 'number' && Number.isFinite(e[1]) && e[0] !== '' && e[0].length <= LIMITS.key && !LOOKS.has(e[0]));
  return { name: p?.name ?? p?.title, numbers: Object.fromEntries(numbers.slice(0, LIMITS.numbers)) };
}

class Collector {
  readonly features: Feature[] = [];
  private points = 0;

  coord(lon: unknown, lat: unknown): LngLat {
    if (++this.points > LIMITS.points) throw new FileError('too_many');
    const [x, y] = [typeof lon === 'string' && lon.trim() ? Number(lon) : lon, typeof lat === 'string' && lat.trim() ? Number(lat) : lat];
    if (typeof x !== 'number' || typeof y !== 'number' || !(Math.abs(x) <= 180 && Math.abs(y) <= 90)) throw new FileError('coordinates');
    return [x, y];
  }

  add(geometry: Geometry, { name, numbers }: About) {
    if (geometry.type === 'LineString' && geometry.coordinates.length < 2) return;
    if (geometry.type === 'Polygon') {
      geometry.coordinates = geometry.coordinates.filter((r) => r.length >= 4);
      if (!geometry.coordinates.length) return;
    }
    if (this.features.length >= LIMITS.features) throw new FileError('too_many');
    const text = typeof name === 'string' || typeof name === 'number' ? String(name).trim().slice(0, LIMITS.name) : '';
    this.features.push({ type: 'Feature', properties: { ...numbers, ...(text && { name: text }) }, geometry });
  }

  done(): FeatureCollection {
    if (!this.features.length) throw new FileError('empty');
    return { type: 'FeatureCollection', features: this.features };
  }
}

const closed = (ring: LngLat[]) => {
  const [a, b] = [ring[0], ring.at(-1)];
  return a && b && (a[0] !== b[0] || a[1] !== b[1]) ? [...ring, a] : ring;
};
const list = (v: unknown): unknown[] => {
  if (!Array.isArray(v)) throw new FileError('broken');
  return v;
};

function fromGeoJson(text: string): FeatureCollection {
  let root: unknown;
  try {
    root = JSON.parse(text);
  } catch {
    throw new FileError('broken');
  }
  const out = new Collector();
  const pos = (v: unknown) => {
    const p = list(v);
    return out.coord(p[0], p[1]);
  };
  const line = (v: unknown) => list(v).map(pos);
  const rings = (v: unknown) => list(v).map((r) => closed(line(r)));
  const visit = (node: unknown, about: About, depth: number) => {
    if (depth > LIMITS.depth || typeof node !== 'object' || node === null) throw new FileError('broken');
    const o = node as Record<string, unknown>;
    const c = o.coordinates;
    switch (o.type) {
      case 'FeatureCollection':
        return list(o.features).forEach((f) => visit(f, {}, depth + 1));
      case 'Feature': {
        const p = o.properties as Record<string, unknown> | null | undefined;
        if (o.geometry !== null) visit(o.geometry, aboutOf(p), depth + 1);
        return;
      }
      case 'GeometryCollection':
        return list(o.geometries).forEach((g) => visit(g, about, depth + 1));
      case 'Point':
        return out.add({ type: 'Point', coordinates: pos(c) }, about);
      case 'MultiPoint':
        return list(c).forEach((p) => out.add({ type: 'Point', coordinates: pos(p) }, about));
      case 'LineString':
        return out.add({ type: 'LineString', coordinates: line(c) }, about);
      case 'MultiLineString':
        return list(c).forEach((l) => out.add({ type: 'LineString', coordinates: line(l) }, about));
      case 'Polygon':
        return out.add({ type: 'Polygon', coordinates: rings(c) }, about);
      case 'MultiPolygon':
        return list(c).forEach((p) => out.add({ type: 'Polygon', coordinates: rings(p) }, about));
      default:
        throw new FileError('broken');
    }
  };
  visit(root, {}, 0);
  return out.done();
}

function parseXml(text: string): Element {
  if (/<!DOCTYPE|<!ENTITY/i.test(text)) throw new FileError('broken');
  const doc = new DOMParser().parseFromString(text, 'application/xml');
  if (doc.getElementsByTagName('parsererror').length || !doc.documentElement) throw new FileError('broken');
  return doc.documentElement;
}
const all = (e: Element, tag: string) => [...e.getElementsByTagNameNS('*', tag)];
const child = (e: Element, tag: string) => [...e.children].find((c) => c.localName === tag);
const nameOf = (e: Element) => child(e, 'name')?.textContent ?? undefined;

function fromGpx(root: Element): FeatureCollection {
  const out = new Collector();
  const pos = (e: Element) => out.coord(e.getAttribute('lon'), e.getAttribute('lat'));
  for (const e of all(root, 'wpt')) out.add({ type: 'Point', coordinates: pos(e) }, { name: nameOf(e) });
  for (const e of all(root, 'rte')) out.add({ type: 'LineString', coordinates: all(e, 'rtept').map(pos) }, { name: nameOf(e) });
  for (const e of all(root, 'trk'))
    for (const s of all(e, 'trkseg')) out.add({ type: 'LineString', coordinates: all(s, 'trkpt').map(pos) }, { name: nameOf(e) });
  return out.done();
}

function fromKml(root: Element): FeatureCollection {
  const out = new Collector();
  const line = (e: Element | undefined) =>
    (e ? (all(e, 'coordinates')[0]?.textContent ?? '') : '')
      .trim()
      .split(/\s+/)
      .filter(Boolean)
      .map((t) => {
        const [lon, lat] = t.split(',');
        return out.coord(lon, lat);
      });
  for (const mark of all(root, 'Placemark')) {
    const name = nameOf(mark);
    for (const e of all(mark, 'Point')) {
      const [p] = line(e);
      if (p) out.add({ type: 'Point', coordinates: p }, { name });
    }
    for (const e of all(mark, 'LineString')) out.add({ type: 'LineString', coordinates: line(e) }, { name });
    for (const e of all(mark, 'Polygon')) {
      const outer = all(e, 'outerBoundaryIs')[0];
      const holes = all(e, 'innerBoundaryIs').map((h) => closed(line(h)));
      out.add({ type: 'Polygon', coordinates: [closed(line(outer)), ...holes] }, { name });
    }
  }
  return out.done();
}

/** The content decides the format, not the file extension. */
export function parseGeoFile(text: string): FeatureCollection {
  if (text.length > LIMITS.bytes) throw new FileError('too_big');
  const src = text.replace(/^\uFEFF/, '').trimStart();
  if (src.startsWith('{')) return fromGeoJson(src);
  if (!src.startsWith('<')) throw new FileError('format');
  const root = parseXml(src);
  if (root.localName === 'gpx') return fromGpx(root);
  if (root.localName === 'kml') return fromKml(root);
  throw new FileError('format');
}

const esc = (s: string) =>
  s
    // Control characters are not allowed in XML 1.0 even when escaped.
    .replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\uFFFE\uFFFF]/g, '')
    .replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const xmlName = (f: Feature) => (f.properties.name ? `<name>${esc(f.properties.name)}</name>` : '');

export type ExportFormat = 'geojson' | 'gpx' | 'kml';

/** GPX has no polygons: rings are written as closed tracks. */
export function writeGeoFile(fc: FeatureCollection, format: ExportFormat, title: string): string {
  if (format === 'geojson') return JSON.stringify(fc);
  if (format === 'gpx') {
    const pt = (tag: string, [lon, lat]: LngLat, inner = '') => `<${tag} lat="${lat}" lon="${lon}">${inner}</${tag}>`;
    const seg = (l: LngLat[]) => `<trkseg>${l.map((p) => pt('trkpt', p)).join('')}</trkseg>`;
    const points = fc.features.flatMap((f) => (f.geometry.type === 'Point' ? [pt('wpt', f.geometry.coordinates, xmlName(f))] : []));
    const tracks = fc.features.flatMap((f) =>
      f.geometry.type === 'LineString'
        ? [`<trk>${xmlName(f)}${seg(f.geometry.coordinates)}</trk>`]
        : f.geometry.type === 'Polygon'
          ? [`<trk>${xmlName(f)}${f.geometry.coordinates.map(seg).join('')}</trk>`]
          : [],
    );
    return `<?xml version="1.0" encoding="UTF-8"?>\n<gpx version="1.1" creator="Jafari Maps" xmlns="http://www.topografix.com/GPX/1/1"><metadata><name>${esc(title)}</name></metadata>${points.join('')}${tracks.join('')}</gpx>\n`;
  }
  const coords = (l: LngLat[]) => `<coordinates>${l.map((p) => p.join(',')).join(' ')}</coordinates>`;
  const ring = (tag: string, r: LngLat[]) => `<${tag}><LinearRing>${coords(r)}</LinearRing></${tag}>`;
  const body = fc.features.map((f) => {
    const g = f.geometry;
    const shape =
      g.type === 'Point'
        ? `<Point>${coords([g.coordinates])}</Point>`
        : g.type === 'LineString'
          ? `<LineString><tessellate>1</tessellate>${coords(g.coordinates)}</LineString>`
          : `<Polygon>${g.coordinates.map((r, i) => ring(i ? 'innerBoundaryIs' : 'outerBoundaryIs', r)).join('')}</Polygon>`;
    return `<Placemark>${xmlName(f)}${shape}</Placemark>`;
  });
  return `<?xml version="1.0" encoding="UTF-8"?>\n<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>${esc(title)}</name>${body.join('')}</Document></kml>\n`;
}

export function* eachPoint(fc: FeatureCollection): Generator<LngLat> {
  for (const { geometry: g } of fc.features)
    if (g.type === 'Point') yield g.coordinates;
    else if (g.type === 'LineString') yield* g.coordinates;
    else for (const r of g.coordinates) yield* r;
}
