import type { DatasetInfo, Language } from '@jafari/maps';
import { api } from './api';
import { timeOf } from './freshness';
import type { LayerAccess } from '../features/places/layers';

/** Names of the sources as in geosource::registry; a new one is shown by its id. */
const NAMES: Record<string, string> = {
  osm: 'OpenStreetMap',
  naturalearth: 'Natural Earth',
  overture: 'Overture Maps',
  openaddresses: 'OpenAddresses',
  geonames: 'GeoNames',
  'copernicus-dem': 'Copernicus DEM',
  'copernicus-dem-90': 'Copernicus DEM',
  etopo: 'ETOPO 2022',
  cldr: 'Unicode CLDR',
  wikidata: 'Wikidata',
};
export const sourceName = (id: string) => NAMES[id] ?? id;

/** The credit of the source that the dataset itself carries. */
export function sourceUrl(d: DatasetInfo | null, id: string): string | undefined {
  const name = sourceName(id).toLowerCase();
  const url = d?.attribution?.find((a) => a.text.toLowerCase().includes(name))?.url;
  return url && /^https?:/.test(url) ? url : undefined;
}

// ---------------------------------------------------------------------------
// Data Engine: docs/P1_OPEN_DATA.md, sections 2, 3 and 8. The server writes times
// as RFC 3339; here they are seconds since 1970, see `withSeconds`.

export type Names = Partial<Record<Language, string>>;
export type Readiness = 'ready' | 'needs_key' | 'needs_agreement' | 'unavailable';
export type SourceStatus = 'current' | 'local' | 'stale' | 'unavailable' | 'empty';
export type SourceKind = 'observation' | 'forecast' | 'reference';
export const FORMATS = ['json', 'geojson', 'csv', 'xml', 'kml', 'gpx', 'geoparquet', 'shapefile', 'geopackage', 'wfs', 'wms'] as const;
export type SourceFormat = (typeof FORMATS)[number];
/** A picture service has no objects to import, and WFS is a service too. */
export const FILE_FORMATS = ['geojson', 'csv', 'kml', 'gpx', 'xml', 'json', 'geoparquet', 'shapefile', 'geopackage'] as const;
export const GROUPS = ['services', 'transport', 'nature', 'live', 'other'] as const;
export type Group = (typeof GROUPS)[number];

export interface License {
  id: string;
  attribution: string;
  url: string;
  store: boolean;
  redistribute: boolean;
  commercial: boolean;
  notice?: string;
}
export interface Prop {
  id: string;
  path: string;
  names: Names;
  unit?: string | null;
  scale?: number | null;
}
export interface Mapping {
  records?: string | null;
  id?: string | null;
  lon?: string | null;
  lat?: string | null;
  geometry?: string | null;
  address?: string[];
  name?: Names;
  category?: string | null;
  observed?: string[];
  observed_format?: string | null;
  props?: Prop[];
  [more: string]: unknown;
}
export interface Definition {
  id: string;
  names: Names;
  about?: Names;
  readiness: Readiness;
  reason?: Names;
  license: License;
  group: string;
  theme: string;
  color: string;
  icon: string;
  shape: 'point' | 'line' | 'area' | 'raster';
  kind: SourceKind;
  request?: { format: SourceFormat; urls: string[]; key_header?: string | null; needs_contact?: boolean; [more: string]: unknown } | null;
  schedule: { every: string; fresh_for: string; at_least: string };
  bbox: [number, number, number, number];
  mapping?: Mapping;
  raster?: { layer: string; style?: string; min_zoom: number; max_zoom: number; detail?: { bbox: [number, number, number, number]; max_zoom: number }; dated?: 'day' | 'month' | 'year'; /** The first day there are pictures of. */ since?: string | null } | null;
  /** Of a model: the hours ahead it is counted for. */
  grid?: { steps: number[]; [more: string]: unknown } | null;
  /** Millions of cells: they are moved by a package, not by GeoJSON. */
  cells?: { resolution: number; value: string } | null;
  /** Asked for only while somebody looks at the map. */
  live?: 'satellites' | 'aircraft' | 'ships' | null;
  categories?: { id: string; names: Names; color?: string | null }[];
  internal?: boolean;
  [more: string]: unknown;
}
export type RunState = 'queued' | 'running' | 'done' | 'unchanged' | 'failed' | 'rejected' | 'cancelled';
export interface Run {
  id: number;
  state: RunState;
  cause: string;
  started: number;
  finished: number | null;
  bytes: number;
  read: number;
  dropped: Record<string, number>;
  added: number;
  changed: number;
  removed: number;
  version: number | null;
  error: string | null;
}
export interface SourceVersion {
  version: number;
  created: number;
  observed: number | null;
  fetched: number;
  objects: number;
  current: boolean;
}
export interface SourceState {
  /** A built-in source of the same id waits behind this one, made here. */
  hides_builtin?: boolean;
  definition: Definition;
  builtin: boolean;
  enabled: boolean;
  every: number;
  /** Set here instead of the area of the description; that one is in `definition` as well. */
  area?: Definition['bbox'] | null;
  has_key: boolean;
  status: SourceStatus;
  blocked: string | null;
  current: SourceVersion | null;
  fresh_for: number;
  last_run: Run | null;
  next_run: number | null;
  bytes_on_disk: number;
  /** Tiles that one loading asks for. */
  tiles?: number;
  /** Of a model: how many hours ahead are loaded, and whether the further fields are. */
  model?: { hours: number; extra: boolean; has_extra: boolean; usual: number; most: number } | null;
  by_category: Record<string, number>;
  access: LayerAccess | null;
}
export interface SourceObject {
  id: string;
  geometry: { type: string; coordinates: unknown };
  names?: Names;
  category?: string;
  observed?: number;
  props?: Record<string, unknown>;
}
export interface Field {
  path: string;
  sample: string;
}
export interface TestReport {
  ok: boolean;
  error: string | null;
  millis: number;
  bytes: number;
  read: number;
  dropped: Record<string, number>;
  sample: SourceObject[];
  /** Leaves of the first record of the answer, to choose the fields from. */
  fields?: Field[];
  /** Where a list of records was found. */
  records?: string[];
}
/** A layer of the catalogue made by the administrator. */
export interface Theme {
  id: string;
  names: Names;
  group: string;
  color: string;
  icon: string;
  classes: string[];
  source: string | null;
  filter: { categories?: string[]; kind?: string[] };
  min_zoom: number;
  access: LayerAccess | null;
}

const TIMES = new Set(['created', 'observed', 'fetched', 'started', 'finished', 'next_run']);
/** Times of an answer in seconds. What the definition calls "observed" is a field of the source, not a time. */
export function withSeconds<T>(v: T): T {
  if (Array.isArray(v)) return v.map(withSeconds) as T;
  if (!v || typeof v !== 'object') return v;
  return Object.fromEntries(
    Object.entries(v).map(([k, x]: [string, unknown]) => {
      if (k === 'definition' || k === 'props') return [k, x];
      if (!TIMES.has(k)) return [k, withSeconds(x)];
      const ms = timeOf(x);
      return [k, ms === null ? null : Math.floor(ms / 1000)];
    }),
  ) as T;
}
const timed = async <T>(...a: Parameters<typeof api>): Promise<T> => withSeconds(await api<T>(...a));

const of = (id: string, rest = '') => `/sources/${encodeURIComponent(id)}${rest}`;
export const getSources = (signal?: AbortSignal) => timed<SourceState[]>('/sources', { signal });
export const getRuns = (id: string, signal?: AbortSignal) => timed<Run[]>(of(id, '/runs'), { signal });
export const getVersions = (id: string, signal?: AbortSignal) => timed<SourceVersion[]>(of(id, '/versions'), { signal });
export const addSource = (definition: Definition) => timed<SourceState>('/sources', { method: 'POST', body: { definition } });
export const patchSource = (id: string, body: { enabled?: boolean; every?: number; area?: Definition['bbox'] | null; access?: LayerAccess | null; definition?: Definition; model?: { hours: number; extra: boolean } | null }) => timed<SourceState>(of(id), { method: 'PATCH', body });
export const deleteSource = (id: string) => api<void>(of(id), { method: 'DELETE' });
export const putKey = (id: string, key: string) => api<void>(of(id, '/key'), { method: 'PUT', body: { key } });
export const deleteKey = (id: string) => api<void>(of(id, '/key'), { method: 'DELETE' });
export const testSource = (body: { id: string } | { definition: Definition }, signal?: AbortSignal) => timed<TestReport>('/sources/test', { method: 'POST', body, signal });
export const syncSource = (id: string, day?: string) => api<unknown>(of(id, '/sync'), { method: 'POST', ...(day && { body: { day } }) });
export const cancelSource = (id: string) => api<unknown>(of(id, '/cancel'), { method: 'POST' });
export const rollbackSource = (id: string, version: number) => api<unknown>(of(id, '/rollback'), { method: 'POST', body: { version } });
export const exportUrl = (id: string) => `/api/v1${of(id, '/export')}`;
export const importSource = (file: Blob, o: { name: string; format: string; license: string; attribution: string; url?: string; source?: string }) =>
  timed<SourceState>(`/sources/import?${new URLSearchParams(Object.entries(o).filter(([, v]) => v) as [string, string][])}`, { method: 'POST', body: file });
export const getThemes = (signal?: AbortSignal) => api<Theme[]>('/themes', { signal });
export const saveTheme = (theme: Omit<Theme, 'id'>, id?: string) => api<Theme>(id ? `/themes/${encodeURIComponent(id)}` : '/themes', { method: id ? 'PATCH' : 'POST', body: theme });
export const deleteTheme = (id: string) => api<void>(`/themes/${encodeURIComponent(id)}`, { method: 'DELETE' });

export const isBusy = (s: SourceState) => s.last_run?.state === 'queued' || s.last_run?.state === 'running';
/** The last attempt did not bring data. */
export const hasFailed = (s: SourceState) => s.last_run?.state === 'failed' || s.last_run?.state === 'rejected';

export const SHELVES = ['on', 'off', 'package', 'key', 'unavailable'] as const;
export type Shelf = (typeof SHELVES)[number];
/** Where a source stands in the list. Data brought by a package is in use even if the source itself cannot run. */
export function shelfOf(s: SourceState): Shelf {
  const { readiness, license } = s.definition;
  if (readiness === 'unavailable' || readiness === 'needs_agreement' || !license.store) return 'unavailable';
  if (s.current) return 'on';
  if (s.blocked === 'air_gapped') return 'package';
  if (s.enabled) return 'on';
  if (readiness === 'needs_key' && !s.has_key) return 'key';
  return 'off';
}

/** A picture is of a day, a month or a year: the first minute of it says nothing. */
export const hasDate = (s: SourceState) => isRaster(s) && s.definition.kind !== 'forecast' && !!s.current?.observed && s.current.observed % 86_400 === 0;
/** The server can ask for the pictures of any one day. */
export const hasDays = (s: SourceState) => isRaster(s) && !!s.definition.request?.urls[0]?.includes('{day}');
/** Hours a forecast may be loaded for: whole days up to the last one, and what is set now. */
export function depths(s: SourceState): number[] {
  const m = s.model;
  if (!m) return [];
  const steps = s.definition.grid?.steps ?? [];
  return [...new Set([...steps.filter((h) => h % 24 === 0 && (h <= 168 || h % 48 === 0)), steps.at(-1) ?? m.most, m.usual, m.hours])].filter((h) => h > 0 && h <= m.most).sort((a, b) => a - b);
}

/** Pictures are kept in tiles: they are not objects and are not added to them. */
export const isRaster = (s: SourceState) => s.definition.shape === 'raster';

export function summarize(list: readonly SourceState[]) {
  const sum = (f: (s: SourceState) => number) => list.reduce((n, s) => n + f(s), 0);
  return {
    sources: list.length,
    enabled: sum((s) => Number(s.enabled)),
    objects: sum((s) => (isRaster(s) ? 0 : (s.current?.objects ?? 0))),
    failed: sum((s) => Number(hasFailed(s))),
    duplicates: sum((s) => s.last_run?.dropped.duplicate ?? 0),
    bytes: sum((s) => s.bytes_on_disk),
  };
}

const UNIT = { s: 1, m: 60, h: 3600, d: 86_400 } as const;
/** `15m`, `6h`, `30d` → seconds. */
export function seconds(text: string): number | null {
  const m = /^(\d{1,6})([smhd])$/.exec(text.trim());
  return m && Number(m[1]) > 0 ? Number(m[1]) * UNIT[m[2] as keyof typeof UNIT] : null;
}
export function duration(s: number): string {
  for (const u of ['d', 'h', 'm'] as const) if (s % UNIT[u] === 0) return `${s / UNIT[u]}${u}`;
  return `${s}s`;
}
const STEPS = [60, 300, 900, 1800, 3600, 10_800, 21_600, 43_200, 86_400, 604_800, 2_592_000];
/** What may be chosen for a source: never more often than its owner allows. */
export function intervals(atLeast: string, now: number): number[] {
  const min = seconds(atLeast) ?? 0;
  return [...new Set([...STEPS, min, now])].filter((s) => s > 0 && s >= min).sort((a, b) => a - b);
}

/** A name in the language of the person, otherwise in any there is. */
export const anyName = (names: Names | undefined, lang: Language, fallback = '') => names?.[lang] || names?.ru || names?.en || names?.kk || fallback;

/** An id the server accepts, from an address: `https://api.example.kz/v1/air.json` → `example-air`. */
export function idFrom(address: string, taken: readonly string[]): string {
  let base = 'source';
  try {
    const u = new URL(address);
    // A bare number of the network says nothing about the data.
    const host = /^[\d.]+$|:/.test(u.hostname) ? '' : u.hostname.replace(/^(www|api|data|opendata)\./, '').split('.')[0]!;
    const last = u.pathname.split('/').filter(Boolean).at(-1)?.replace(/\.[a-z0-9]+$/i, '') ?? '';
    base = `${host}-${last}`;
  } catch {
    // Not an address: the plain word stays.
  }
  base = base.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 40).replace(/-+$/, '') || 'source';
  for (let i = 1; ; i++) {
    const id = i === 1 ? base : `${base}-${i}`;
    if (!taken.includes(id)) return id;
  }
}

/** A ZIP is most often a Shapefile; the others are what they are called. */
const SHORT: Record<string, SourceFormat> = { parquet: 'geoparquet', gpkg: 'geopackage', zip: 'shapefile', kmz: 'kml', tsv: 'csv' };
/** The format by the end of the address; the person can change it. */
export function formatOf(address: string): SourceFormat | null {
  const s = address.toLowerCase();
  if (/service=wms/.test(s)) return 'wms';
  if (/service=wfs/.test(s)) return 'wfs';
  const path = s.split(/[?#]/)[0]!;
  const end = /\.(geojson|json|csv|tsv|xml|kml|kmz|gpx|geoparquet|parquet|gpkg|zip)$/.exec(path)?.[1];
  return end ? (SHORT[end] ?? (end as SourceFormat)) : null;
}

/** Coordinates and names stand in the format itself. */
export const needsMapping = (f: SourceFormat) => f === 'json' || f === 'csv' || f === 'xml';

const LIKELY: Record<'id' | 'lon' | 'lat' | 'geometry' | 'name' | 'category' | 'observed', RegExp> = {
  id: /^(id|_id|uid|uuid|guid|code|number|bin|iin)$/i,
  lon: /^(lon|lng|long|longitude|x|долгота|бойлық)$/i,
  lat: /^(lat|latitude|y|широта|ендік)$/i,
  geometry: /^(geometry|geom|wkt|the_geom|shape)$/i,
  name: /^(name|title|name_?ru|name_?kk|name_?kz|name_?en|place|naimenovanie|наименование|название|атауы)$/i,
  category: /^(category|type|kind|class|vid|тип|вид|санат)$/i,
  observed: /^(time|date|datetime|timestamp|updated|updated_?at|observed|observed_?at|last_?update|дата|время)$/i,
};
/** The first guess of what is where, by the last part of a path. */
export function guess(fields: readonly Field[]): Partial<Record<keyof typeof LIKELY, string>> {
  const out: Partial<Record<keyof typeof LIKELY, string>> = {};
  for (const key of Object.keys(LIKELY) as (keyof typeof LIKELY)[]) {
    const found = fields.filter((f) => LIKELY[key].test(f.path.split(/[.@]/).at(-1)!));
    // A coordinate is a number: "x" may well be something else.
    const good = key === 'lon' || key === 'lat' ? found.filter((f) => f.sample.trim() !== '' && Number.isFinite(Number(f.sample.replace(',', '.')))) : found;
    if (good[0]) out[key] = good[0].path;
  }
  return out;
}

/** West, south, east, north from what a person typed; null when it is not an area. */
export function readArea(text: string): [number, number, number, number] | null {
  const v = text.split(/[\s,;]+/).filter(Boolean).map(Number);
  if (v.length !== 4 || !v.every(Number.isFinite)) return null;
  const [w, s, e, n] = v as [number, number, number, number];
  return w >= -180 && e <= 180 && s >= -90 && n <= 90 && w < e && s < n ? [w, s, e, n] : null;
}

/** The first point of a geometry, for a line of a list. */
export function pointOf(g: SourceObject['geometry']): [number, number] | null {
  let c: unknown = g.coordinates;
  while (Array.isArray(c) && Array.isArray(c[0])) c = c[0];
  return Array.isArray(c) && typeof c[0] === 'number' && typeof c[1] === 'number' ? [c[0], c[1]] : null;
}

/** Biggest first. */
export const droppedList = (d: Record<string, number>) => Object.entries(d).filter(([, n]) => n > 0).sort((a, b) => b[1] - a[1]);

/** Formats that carry fields of their own to name and describe an object. KML, GPX and pictures do not. */
export const hasFields = (f: SourceFormat) => needsMapping(f) || f === 'geojson' || f === 'wfs' || f === 'geoparquet' || f === 'shapefile' || f === 'geopackage';

/** How a time is written: a name of the Data Engine; null when it takes a pattern. */
export function timeFormat(sample: string): 'rfc3339' | 'unix' | 'unix_ms' | null {
  const s = sample.trim();
  if (/^\d{9,10}(\.\d+)?$/.test(s)) return 'unix';
  if (/^\d{12,13}$/.test(s)) return 'unix_ms';
  return /^\d{4}-\d\d-\d\d[T ]\d\d:\d\d(:\d\d(\.\d+)?)?(Z|[+-]\d\d:?\d\d)$/.test(s) ? 'rfc3339' : null;
}

/** Properties of the card out of chosen paths: the id is the end of the path, unique. */
export function propsFrom(paths: readonly string[], old: readonly Prop[] = []): Prop[] {
  const ids = new Set<string>();
  return paths.map((path) => {
    const known = old.find((p) => p.path === path);
    const word = path.split('.').at(-1)!.replace(/^@/, '');
    const base = known?.id ?? (word.toLowerCase().replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 32) || 'field');
    let id = base;
    for (let i = 2; ids.has(id); i++) id = `${base}_${i}`;
    ids.add(id);
    return known ? { ...known, id } : { id, path, names: { kk: word, ru: word, en: word } };
  });
}

/** Whether the address may be asked at all: outside only with encryption (the server checks again, after DNS). */
export function goodAddress(text: string, internal: boolean): boolean {
  try {
    const u = new URL(text.replace(/\{[a-z]+\}/g, '0'));
    return !u.username && !u.password && !!u.hostname && (u.protocol === 'https:' || (internal && u.protocol === 'http:'));
  } catch {
    return false;
  }
}
