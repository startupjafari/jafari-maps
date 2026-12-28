import type { Bounds, Language, LngLat } from '@jafari/maps';
import { api } from './api';
import { timeOf } from './freshness';
import { type Planned, readPlanned } from './planned';
import { halves } from './geo';
import { cellOf, type Grid, SINGLE_ZOOM } from './grid';
import type { LayerChoice, Thing } from './nav';
import { isLngLat, isObject } from './storage';

/** The catalogue of thematic layers: docs/P1_OPEN_DATA.md, sections 3 and 8. */
/** `und`: the source does not say of what language the name is. */
export type Names = Partial<Record<Language | 'und', string>>;
export const STATUSES = ['current', 'local', 'stale', 'unavailable', 'empty'] as const;
export type Status = (typeof STATUSES)[number];
export type DataKind = 'observation' | 'forecast' | 'reference';

export interface LayerSource {
  id: string;
  name: string;
  /** By language; empty where the server sends one name. */
  names: Names;
  license: string;
  attribution: string;
  url: string;
  notice?: string;
}
export interface LayerTime {
  kind: DataKind;
  /** Milliseconds. */
  observed: number | null;
  fetched: number | null;
  /** Of a model: when its run began. */
  issued?: number | null;
  /** How long after that the data is fresh, milliseconds. */
  freshFor?: number | null;
  /** The pictures of a source are of a day, or gathered over a month or a year. */
  dated?: Dated;
}
/** What the date of a picture is exact to. */
export type Dated = 'day' | 'month' | 'year';
/** A time a model has a picture for; a sum also has the beginning of its interval. */
export interface ModelTime {
  at: number;
  since: number | null;
}
/** A picture of one day that the server keeps, `raster.versions`. */
export interface PictureVersion {
  version: string;
  at: number;
  /** The one that is shown unless another is asked for. */
  current: boolean;
}
export interface LayerCategory {
  id: string;
  names: Names;
  count: number | null;
  color: string | null;
  /** Lines of a forecast. */
  dashed?: boolean;
}
export interface LegendEntry {
  color: string;
  names: Names;
}
export interface LayerRaster {
  version: string;
  minZoom: number;
  maxZoom: number;
  bbox: Bounds;
  detail: { bbox: Bounds; maxZoom: number } | null;
  layer: string | null;
  /** The quantity of a model: `temperature`, `wind`, `clouds-low`. */
  field: string | null;
  times: ModelTime[];
  /** The only time there is, for what is just ahead. */
  now: boolean;
  /** Colours of the poles, where there are no tiles. */
  poles: [string, string] | null;
  versions: PictureVersion[];
  dated: Dated;
  /** A place is photographed on days of its own: a day has pictures of some places only. */
  places: boolean;
}
export interface CatalogLayer {
  id: string;
  group: string;
  /** What the source is about, `satellite` or `weather`; `null` for the map itself. */
  theme: string | null;
  names: Names;
  origin: 'map' | 'source';
  geometry: 'point' | 'line' | 'area' | 'raster';
  color: string;
  icon: string;
  minZoom: number;
  count: number | null;
  /** Changes together with the objects. */
  version: string;
  classes: string[];
  categories: LayerCategory[];
  source: LayerSource | null;
  time: LayerTime | null;
  status: Status;
  raster: LayerRaster | null;
  legend: LegendEntry[];
  /** What the data is and is not, in the words of the description of the source. */
  about: Names;
  /** What no objects mean, in words: `There are no hurricanes now`. */
  nothing: Names;
  /** Data that cannot be had now, and why. There is nothing to switch on. */
  closed: { by: 'needs_agreement' | 'unavailable'; reason: Names } | null;
  /** Values by territories: not marks but a map of its own, features/statistics. */
  statistics: boolean;
  /** Of the countries of the world, not of the parts of one. */
  countries: boolean;
  /** Of the regions of any country: one is asked for. */
  regions: boolean;
  /** Layers with the same word may have records of the same events: together they show an event once. */
  sameEvent: string | null;
}
export interface Catalog {
  groups: { id: string; names: Names }[];
  layers: CatalogLayer[];
  /** The server is still counting the objects of the map: the list is not complete. */
  preparing: boolean;
  /** Of the world: on how many of its maps the objects are counted. `null`: on all of them. */
  counted: { of: number; all: number } | null;
}

/** Rivers, lakes, forests and parks are drawn by the map: such a layer changes how they look and asks for nothing. */
export const isBase = (l: Pick<CatalogLayer, 'origin' | 'geometry'>) => l.origin === 'map' && l.geometry === 'area';
/** Classes that stand for many unlike things: a layer that takes some of them has no right to hide the rest. */
const MIXED = new Set(['poi_other', 'office', 'pitch', 'sand', 'cemetery']);
export const ownClasses = (l: CatalogLayer) => l.classes.filter((c) => !MIXED.has(c));
export const nameOf = (names: Names, lang: Language, or: string) => names[lang] || names.ru || names.en || names.kk || names.und || or;

const HEX = /^#[0-9a-f]{6}$/i;
const hex = (v: unknown) => (typeof v === 'string' && HEX.test(v) ? v : null);
const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.filter(isObject) : []);
const text = (v: unknown, or = '') => (typeof v === 'string' ? v : or);
const number = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const names = (v: unknown): Names =>
  isObject(v) ? Object.fromEntries(Object.entries(v).filter((e): e is [string, string] => ['kk', 'ru', 'en', 'und'].includes(e[0]) && typeof e[1] === 'string')) : {};
const oneOf = <T extends string>(v: unknown, all: readonly T[], or: T) => all.find((x) => x === v) ?? or;
export const isBounds = (v: unknown): v is Bounds => Array.isArray(v) && v.length === 4 && v.every(Number.isFinite);
/** Only links that lead to a page: the text comes from the description of a source. */
export const webLink = (v: unknown): string | null => (typeof v === 'string' && /^https?:\/\//i.test(v) ? v : null);

export function readSource(v: unknown): LayerSource | null {
  if (!isObject(v) || !v.id) return null;
  const id = text(v.id);
  const name = text(v.name) || id;
  return { id, name, names: names(v.names), license: text(v.license), attribution: text(v.attribution) || name, url: webLink(v.url) ?? '', notice: text(v.notice) || undefined };
}
const freshFor = (v: unknown) => ((number(v) ?? 0) > 0 ? number(v)! * 1000 : null);
const time = (v: unknown): LayerTime | null =>
  isObject(v) ? { kind: oneOf(v.kind, ['observation', 'forecast', 'reference'], 'reference'), observed: timeOf(v.observed), fetched: timeOf(v.fetched), issued: timeOf(v.issued), freshFor: freshFor(v.fresh_for) } : null;
const modelTimes = (v: unknown): ModelTime[] =>
  list(v)
    .flatMap((x) => (timeOf(x.at) === null ? [] : [{ at: timeOf(x.at)!, since: timeOf(x.since) }]))
    .sort((a, b) => a.at - b.at);

const DATED = ['day', 'month', 'year'] as const;
/** Newest first. */
const pictureVersions = (v: unknown): PictureVersion[] =>
  list(v)
    .flatMap((x) => {
      const at = timeOf(x.at);
      const version = typeof x.version === 'number' ? String(x.version) : text(x.version);
      return at === null || !version ? [] : [{ version, at, current: x.current === true }];
    })
    .sort((a, b) => b.at - a.at);

function layer(l: Record<string, unknown>): CatalogLayer {
  const raster = isObject(l.raster) && isBounds(l.raster.bbox) ? l.raster : null;
  const t = time(l.time);
  const count = number(l.count);
  return {
    id: text(l.id),
    group: text(l.group),
    theme: text(l.theme) || null,
    names: names(l.names),
    origin: oneOf(l.origin, ['map', 'source'], 'source'),
    geometry: oneOf(l.geometry, ['point', 'line', 'area', 'raster'], 'point'),
    color: hex(l.color) ?? '#6ca8ff',
    icon: text(l.icon),
    minZoom: number(l.min_zoom) ?? 0,
    count,
    version: String(l.version ?? `${t?.observed ?? ''}/${count ?? ''}`),
    classes: Array.isArray(l.classes) ? l.classes.filter((c) => typeof c === 'string') : [],
    categories: list(l.categories).map((c) => ({ id: text(c.id), names: names(c.names), count: number(c.count), color: hex(c.color), dashed: c.dashed === true })),
    source: readSource(l.source),
    time: t && raster ? { ...t, dated: oneOf(raster.dated, DATED, 'day') } : t,
    status: oneOf(l.status, STATUSES, 'local'),
    raster: raster && {
      version: String(raster.version ?? ''),
      minZoom: number(raster.min_zoom) ?? 0,
      maxZoom: number(raster.max_zoom) ?? 0,
      bbox: raster.bbox as Bounds,
      detail: isObject(raster.detail) && isBounds(raster.detail.bbox) ? { bbox: raster.detail.bbox, maxZoom: number(raster.detail.max_zoom) ?? 0 } : null,
      layer: text(raster.layer) || null,
      field: text(raster.field) || null,
      times: modelTimes(raster.times),
      now: raster.now === true,
      poles: Array.isArray(raster.poles) && raster.poles.length === 2 && raster.poles.every((c) => typeof c === 'string' && /^#[0-9a-f]{8}$/i.test(c)) ? (raster.poles as [string, string]) : null,
      versions: pictureVersions(raster.versions),
      dated: oneOf(raster.dated, DATED, 'day'),
      places: raster.places === true,
    },
    legend: list(l.legend).flatMap((e) => (hex(e.color) ? [{ color: hex(e.color)!, names: names(e.names) }] : [])),
    about: names(l.about),
    nothing: names(l.nothing),
    closed: l.readiness === 'needs_agreement' || l.readiness === 'unavailable' ? { by: l.readiness, reason: names(l.reason) } : null,
    statistics: l.statistics === true,
    countries: l.territories === 'countries',
    regions: l.territories === 'regions',
    sameEvent: text(l.same_event) || null,
  };
}

const counted = (v: unknown): Catalog['counted'] => {
  const [of, all] = Array.isArray(v) ? v.map(number) : [];
  return typeof of === 'number' && typeof all === 'number' && of < all ? { of, all } : null;
};

/** The server is ours but may be newer: a value we do not know is replaced, a layer without a usable id is left out. */
export function readCatalog(v: unknown): Catalog {
  const o = isObject(v) ? v : {};
  return {
    preparing: o.preparing === true,
    counted: counted(o.counted),
    groups: list(o.groups).map((g) => ({ id: text(g.id), names: names(g.names) })),
    layers: list(o.layers)
      .filter((l) => /^[a-z0-9][a-z0-9_-]{0,63}$/.test(text(l.id)))
      .map(layer),
  };
}

export const getCatalog = (dataset: string, signal?: AbortSignal) => api<unknown>(`/catalog?${new URLSearchParams({ dataset })}`, { signal }).then(readCatalog);

export interface Mark {
  at: LngLat;
  /** Objects here: more than one is a group. */
  n: number;
  id: string | null;
  name: string;
  category: string | null;
  color: string | null;
  size: number | null;
  bounds: Bounds | null;
  /** Objects of a group by category; those without one are not counted. An older server does not say. */
  by: Record<string, number> | null;
}
export interface MapShape {
  id: string;
  name: string;
  category: string | null;
  color: string | null;
  lines: LngLat[][];
  areas: LngLat[][][];
}
export interface LayerMarks {
  /** Objects in the asked window. */
  total: number;
  truncated: boolean;
  /** Events another layer on the map shows, not in `total`: in the window and in the whole layer. */
  repeated?: number;
  repeatedAll?: number;
  marks: Mark[];
  /** Some countries in view are still being prepared: ask again. */
  partial?: boolean;
  shapes: MapShape[];
  /** The grid the groups were made on, as it was asked for. */
  grid?: { zoom: number; among: number };
}
export const NO_MARKS: LayerMarks = { total: 0, truncated: false, marks: [], shapes: [] };

const isLine = (v: unknown): v is LngLat[] => Array.isArray(v) && v.length > 1 && v.every(isLngLat);
const isLines = (v: unknown): v is LngLat[][] => Array.isArray(v) && v.length > 0 && v.every(isLine);
const isAreas = (v: unknown): v is LngLat[][][] => Array.isArray(v) && v.length > 0 && v.every(isLines);

const counts = (v: unknown) => (isObject(v) ? Object.fromEntries(Object.entries(v).filter((e): e is [string, number] => (number(e[1]) ?? 0) > 0)) : null);

/** `line` is a MultiLineString and `area` a MultiPolygon, as in GeoJSON. */
function shape(s: Record<string, unknown>): MapShape[] {
  const c = s.coordinates;
  const common = { id: text(s.id), name: text(s.name), category: text(s.category) || null, color: hex(s.color) };
  if (s.type === 'line' && isLines(c)) return [{ ...common, lines: c, areas: [] }];
  if (s.type === 'area' && isAreas(c)) return [{ ...common, lines: [], areas: c }];
  return [];
}

export function readMarks(v: unknown): Record<string, LayerMarks> {
  const layers = isObject(v) && isObject(v.layers) ? v.layers : {};
  const partial = isObject(v) && v.partial === true;
  return Object.fromEntries(
    Object.entries(layers).map(([id, l]) => {
      const o = isObject(l) ? l : {};
      const marks = list(o.marks).flatMap((m): Mark[] => {
        if (!isLngLat(m.at)) return [];
        const n = Math.max(1, Math.trunc(number(m.n) ?? 1));
        return [{ at: m.at, n, id: text(m.id) || null, name: text(m.name), category: text(m.category) || null, color: hex(m.color), size: number(m.size), bounds: isBounds(m.bounds) ? m.bounds : null, by: counts(m.by) }];
      });
      const shapes = list(o.shapes).flatMap(shape);
      return [id, { total: number(o.total) ?? marks.reduce((s, m) => s + m.n, shapes.length), truncated: o.truncated === true, repeated: number(o.repeated) ?? 0, repeatedAll: number(o.repeated_all) ?? 0, marks, shapes, ...(partial && { partial }) }];
    }),
  );
}

/** `education:school+college`, as the server reads it. */
export const layerParam = (id: string, choice: LayerChoice) => (typeof choice === 'object' ? `${id}:${choice.join('+')}` : id);

export interface MarksRequest {
  dataset: string;
  layers: string[];
  bbox: Bounds;
  zoom: number;
  /** Size of the cells the marks are gathered in: the more "layers", the larger, see `amongAt`. */
  among: number;
  /** Layers on the map that may have the same events and are asked for apart. */
  beside: { layer: string; categories: readonly string[]; q: string }[];
  q: string;
  lang: Language;
}
const askMarks = (p: MarksRequest, bbox: Bounds, signal?: AbortSignal) =>
  api<unknown>(
    `/catalog/objects?${new URLSearchParams({
      dataset: p.dataset,
      layers: p.layers.join(','),
      bbox: bbox.map((v) => +v.toFixed(5)).join(','),
      zoom: String(p.zoom),
      among: String(p.among),
      lang: p.lang,
      ...(p.beside.length ? { with: JSON.stringify(p.beside) } : {}),
      ...(p.q ? { q: p.q } : {}),
    })}`,
    { signal },
  ).then(readMarks);

export const getMarks = async (p: MarksRequest, signal?: AbortSignal) =>
  (await Promise.all(halves(p.bbox).map((b) => askMarks(p, b, signal)))).reduce((a, b) => joinMarks(a, b, p));

/** An answer has one mark of a layer in a cell. */
function oneOfCell(marks: readonly Mark[], grid: Grid): Mark[] {
  const cells = new Map<string, Mark>();
  for (const m of marks) {
    const cell = cellOf(m.at, grid).join();
    if (m.n > (cells.get(cell)?.n ?? 0)) cells.set(cell, m);
  }
  return [...cells.values()];
}

/** Each window has only its own side of a shape that lies over the line; what both have must not be painted twice. */
function joinShapes(a: readonly MapShape[], b: readonly MapShape[]): MapShape[] {
  const out = new Map(a.map((s) => [s.id, s]));
  const more = <T,>(x: T[], y: T[]) => {
    const has = new Set(x.map((v) => JSON.stringify(v)));
    return [...x, ...y.filter((v) => !has.has(JSON.stringify(v)))];
  };
  for (const s of b) {
    const old = out.get(s.id);
    out.set(s.id, old ? { ...old, lines: more(old.lines, s.lines), areas: more(old.areas, s.areas) } : s);
  }
  return [...out.values()];
}

/** Two windows that meet at the 180th meridian. */
export function joinMarks(a: Record<string, LayerMarks>, b: Record<string, LayerMarks>, grid: Grid): Record<string, LayerMarks> {
  const out = { ...a };
  for (const [id, y] of Object.entries(b)) {
    const x = out[id];
    if (!x) {
      out[id] = y;
      continue;
    }
    // What lies over the line comes with both, and a group in a cell between the windows as well: the fuller one is right.
    const seen = new Set([...x.marks.flatMap((m) => m.id ?? []), ...x.shapes.map((s) => s.id)]);
    out[id] = {
      total: x.total + y.total,
      truncated: x.truncated || y.truncated,
      repeated: (x.repeated ?? 0) + (y.repeated ?? 0),
      // Of the whole layer: the same in both.
      repeatedAll: Math.max(x.repeatedAll ?? 0, y.repeatedAll ?? 0),
      marks: grid.zoom < SINGLE_ZOOM ? oneOfCell([...x.marks, ...y.marks], grid) : [...x.marks, ...y.marks.filter((m) => !m.id || !seen.has(m.id))],
      shapes: joinShapes(x.shapes, y.shapes),
      ...((x.partial || y.partial) && { partial: true }),
    };
  }
  return out;
}

export interface ThingProp {
  id: string;
  names: Names;
  unit: string | null;
  value: string | number | boolean;
  /** The value in words, with its unit: it is a code itself. */
  texts: Names;
}
export interface ThingCard {
  id: string;
  layer: string;
  names: Names;
  category: { id: string; names: Names } | null;
  position: LngLat;
  bbox: Bounds | null;
  observed: number | null;
  until: number | null;
  props: ThingProp[];
  source: LayerSource | null;
  time: LayerTime | null;
  status: Status;
  /** The camera gives a picture. */
  snapshot: boolean;
  page: string | null;
  /** The same event as other sources tell it: nothing of it is in this card. */
  also: ThingCard[];
  planned: Planned | null;
  /** What else is planned in the same place, by time. */
  beside: { id: string; names: Names; category: string | null; planned: Planned }[];
}

export function readThing(v: unknown): ThingCard | null {
  if (!isObject(v) || !isLngLat(v.position)) return null;
  const c = isObject(v.category) ? v.category : null;
  const page = webLink(v.page);
  return {
    id: text(v.id),
    layer: text(v.layer),
    names: names(v.names),
    category: c && { id: text(c.id), names: names(c.names) },
    position: v.position,
    bbox: isBounds(v.bbox) ? v.bbox : null,
    observed: timeOf(v.observed),
    until: timeOf(v.until),
    props: list(v.props).flatMap((p): ThingProp[] => {
      const value = p.value;
      // The page of the owner has its own line.
      if ((typeof value !== 'string' && typeof value !== 'number' && typeof value !== 'boolean') || value === '' || (page && value === page)) return [];
      return [{ id: text(p.id), names: names(p.names), unit: text(p.unit) || null, value, texts: names(p.texts) }];
    }),
    source: readSource(v.source),
    time: time(v.time),
    status: oneOf(v.status, STATUSES, 'local'),
    snapshot: v.snapshot === true,
    page,
    also: list(v.also).flatMap((x) => readThing({ ...x, also: [] }) ?? []),
    planned: readPlanned(v.planned),
    beside: list(v.beside).flatMap((x) => {
      const planned = readPlanned(x.planned);
      return planned && text(x.id) ? [{ id: text(x.id), names: names(x.names), category: text(x.category) || null, planned }] : [];
    }),
  };
}

const thingPath = (o: Thing) => `/sources/${encodeURIComponent(o.source)}/objects/${encodeURIComponent(o.id)}`;
export const getThing = (o: Thing, lang: Language, signal?: AbortSignal) => api<unknown>(`${thingPath(o)}?${new URLSearchParams({ lang })}`, { signal }).then(readThing);

/** Fetched, not put into `src`: only so the time of the picture and its failure are known. */
export async function getSnapshot(o: Thing, signal?: AbortSignal): Promise<{ blob: Blob; received: number | null }> {
  const res = await fetch(`/api/v1${thingPath(o)}/snapshot`, { signal, credentials: 'same-origin' });
  const blob = await res.blob();
  if (!res.ok || !/^image\/(jpeg|png|webp)/.test(blob.type)) throw new Error(`snapshot: ${res.status}`);
  const at = Date.parse(res.headers.get('last-modified') ?? '');
  return { blob, received: Number.isFinite(at) ? at : null };
}

/** The chosen time while the model has it, otherwise the first that is not over; an old forecast has only its last. */
export function timeFor(times: readonly ModelTime[], at: number | null, now: number): ModelTime | null {
  return times.find((t) => t.at === at) ?? times.find((t) => t.at >= now) ?? times.at(-1) ?? null;
}

export interface PointValue {
  value: number;
  /** Where the wind blows from, degrees. */
  from: number | null;
  since: number | null;
}
export interface PointForecast {
  names: Names;
  issued: number | null;
  freshFor: number | null;
  status: Status;
  /** `calculated`: by our server from other quantities of the model. */
  fields: { id: string; names: Names; unit: string; calculated: boolean }[];
  times: { at: number; values: Record<string, PointValue> }[];
  source: LayerSource | null;
}

export function readForecast(v: unknown): PointForecast {
  const o = isObject(v) ? v : {};
  const values = (x: unknown) =>
    Object.fromEntries(
      Object.entries(isObject(x) ? x : {}).flatMap(([id, f]): [string, PointValue][] => {
        const value = isObject(f) ? number(f.value) : null;
        return isObject(f) && value !== null ? [[id, { value, from: number(f.from), since: timeOf(f.since) }]] : [];
      }),
    );
  return {
    names: names(o.names),
    issued: timeOf(o.issued),
    freshFor: freshFor(o.fresh_for),
    status: oneOf(o.status, STATUSES, 'local'),
    fields: list(o.fields).map((f) => ({ id: text(f.id), names: names(f.names), unit: text(f.unit), calculated: f.calculated === true })),
    times: list(o.times).flatMap((x) => (timeOf(x.at) === null ? [] : [{ at: timeOf(x.at)!, values: values(x.values) }])),
    source: readSource(o.source),
  };
}
export const getForecast = (id: string, [lon, lat]: LngLat, signal?: AbortSignal) =>
  api<unknown>(`/sources/${encodeURIComponent(id)}/forecast?${new URLSearchParams({ lon: lon.toFixed(4), lat: lat.toFixed(4) })}`, { signal }).then(readForecast);

/** `at` is one of the times of the layer, for those of a model; `version` is one of its days. */
export const imageUrl = (l: CatalogLayer, at: number | null = null, version: string = l.raster?.version ?? '') => {
  const base = `/api/v1/sources/${encodeURIComponent(l.source?.id ?? l.id)}/images/${encodeURIComponent(version)}`;
  const which = at !== null && l.raster?.layer ? `?${new URLSearchParams({ layer: l.raster.layer, time: new Date(at).toISOString() })}` : '';
  return (z: number, x: number, y: number) => `${base}/${z}/${x}/${y}${which}`;
};

/** A picture from space: the ground of the look “Satellite”, never a layer of its own. */
export const isPicture = (l: Pick<CatalogLayer, 'geometry' | 'raster' | 'theme'>) => l.theme === 'satellite' && l.geometry === 'raster' && !l.raster?.times.length;
