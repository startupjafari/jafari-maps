import type { Bounds, LngLat } from '@jafari/maps';
import { api } from '../../lib/api';
import { type Mark, type Names, STATUSES, type Status } from '../../lib/catalog';
import { timeOf } from '../../lib/freshness';
import { onEarth } from '../../lib/geo';
import type { Grid } from '../../lib/grid';
import { isLngLat, isObject } from '../../lib/storage';

/** Events, rules and alerts as docs/EVENTS.md tells them. The answers are read, not trusted: what does not fit is left out. */
export const KINDS = ['earthquake', 'fire', 'flood', 'weather', 'air', 'infrastructure', 'internal', 'storm', 'volcano'] as const;
export type Kind = (typeof KINDS)[number];
/** From the least to the most. */
export const LEVELS = ['info', 'warning', 'critical'] as const;
export type Level = (typeof LEVELS)[number];
export type Counts = Record<Level, number>;

export interface Happening {
  /** `source/object` */
  id: string;
  source: string;
  object: string;
  kind: Kind;
  level: Level;
  value: number | null;
  names: Names;
  at: number;
  position: LngLat;
  /** The source does not always say when it was; then `at` is when we heard of it. */
  observed: number | null;
  status: Status;
  also: { source: string; object: string }[];
}
export interface Feed {
  events: Happening[];
  /** Where the older ones begin; `null`: these are all. */
  next: string | null;
  now: number;
}
/** A place of the map: a lone event, or how many of each level there are. */
export interface EventMark {
  at: LngLat;
  n: number;
  bounds: Bounds | null;
  by: Counts;
  event: Happening | null;
}
export interface EventMarks {
  marks: EventMark[];
  grid: Grid;
  now: number;
}
export interface Rule {
  prop: string;
  names: Names;
  unit: string | null;
  steps: [number, Level][];
}
export interface EventSource {
  id: string;
  names: Names;
  kind: Kind;
  status: Status;
  enabled: boolean;
  /** There is a version to look at. */
  loaded: boolean;
  observed: number | null;
  fetched: number | null;
  rule: Rule | null;
  counts: Counts;
  license: string;
  attribution: string;
}
export interface Summary {
  kinds: Partial<Record<Kind, Counts>>;
  sources: EventSource[];
  now: number;
}

const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.filter(isObject) : []);
const text = (v: unknown) => (typeof v === 'string' ? v : '');
const number = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const oneOf = <T extends string>(v: unknown, all: readonly T[]): T | null => all.find((x) => x === v) ?? null;
const names = (v: unknown): Names =>
  isObject(v) ? Object.fromEntries(Object.entries(v).filter((e): e is [string, string] => ['kk', 'ru', 'en'].includes(e[0]) && typeof e[1] === 'string')) : {};
const counts = (v: unknown): Counts => {
  const o = isObject(v) ? v : {};
  return { info: number(o.info) ?? 0, warning: number(o.warning) ?? 0, critical: number(o.critical) ?? 0 };
};
const nowOf = (o: Record<string, unknown>) => timeOf(o.now) ?? Date.now();

function happening(e: Record<string, unknown>): Happening[] {
  const [kind, level, at] = [oneOf(e.kind, KINDS), oneOf(e.severity, LEVELS), timeOf(e.at)];
  const [source, object] = [text(e.source), text(e.object)];
  if (!kind || !level || at === null || !source || !object || !isLngLat(e.position)) return [];
  const also = list(e.also).flatMap((a) => (text(a.source) && text(a.object) ? [{ source: text(a.source), object: text(a.object) }] : []));
  return [{ id: `${source}/${object}`, source, object, kind, level, value: number(e.value), names: names(e.names), at, position: e.position, observed: timeOf(e.observed), status: oneOf(e.status, STATUSES) ?? 'local', also }];
}

export function readFeed(v: unknown): Feed {
  const o = isObject(v) ? v : {};
  return { events: list(o.events).flatMap(happening), next: text(o.next) || null, now: nowOf(o) };
}

const isBounds = (v: unknown): v is Bounds => Array.isArray(v) && v.length === 4 && v.every((x) => number(x) !== null);
export function readEventMarks(v: unknown): EventMarks {
  const o = isObject(v) ? v : {};
  const grid = isObject(o.grid) ? o.grid : {};
  return {
    marks: list(o.marks).flatMap((m): EventMark[] => {
      const n = number(m.n) ?? 0;
      const event = isObject(m.event) ? (happening(m.event)[0] ?? null) : null;
      if (!isLngLat(m.at) || n < 1 || (n === 1 && !event)) return [];
      return [{ at: m.at, n, bounds: isBounds(m.bounds) ? m.bounds : null, by: event ? { ...NONE, [event.level]: 1 } : counts(m.by), event }];
    }),
    grid: { zoom: number(grid.zoom) ?? 0, among: number(grid.among) ?? 1 },
    now: nowOf(o),
  };
}
/** The same as marks of a layer whose categories are the levels. */
export const asMarks = (marks: readonly EventMark[], sizes: Record<Level, number>): Mark[] =>
  marks.map((m) => ({ at: m.at, n: m.n, id: m.event?.id ?? null, name: '', category: m.event?.level ?? null, color: null, size: m.event ? sizes[m.event.level] : null, bounds: m.bounds, by: { ...m.by } }));

function rule(v: unknown): Rule | null {
  if (!isObject(v) || !Array.isArray(v.steps)) return null;
  const steps = v.steps.flatMap((s): [number, Level][] => {
    const level = Array.isArray(s) ? oneOf(s[1], LEVELS) : null;
    return level && number(s[0]) !== null ? [[s[0], level]] : [];
  });
  return { prop: text(v.prop), names: names(v.names), unit: text(v.unit) || null, steps };
}

export function readSummary(v: unknown): Summary {
  const o = isObject(v) ? v : {};
  const kinds = isObject(o.kinds) ? o.kinds : {};
  return {
    kinds: Object.fromEntries(KINDS.filter((k) => Object.hasOwn(kinds, k)).map((k) => [k, counts(kinds[k])])),
    sources: list(o.sources).flatMap((s): EventSource[] => {
      const kind = oneOf(s.kind, KINDS);
      if (!kind || !text(s.id)) return [];
      return [{ id: text(s.id), names: names(s.names), kind, status: oneOf(s.status, STATUSES) ?? 'local', enabled: s.enabled === true, loaded: number(s.version) !== null, observed: timeOf(s.observed), fetched: timeOf(s.fetched), rule: rule(s.rule), counts: counts(s.counts), license: text(s.license).replace(/^LicenseRef-/, ''), attribution: text(s.attribution) }];
    }),
    now: nowOf(o),
  };
}

const add = (a: Counts, b: Counts): Counts => ({ info: a.info + b.info, warning: a.warning + b.warning, critical: a.critical + b.critical });
export const NONE: Counts = { info: 0, warning: 0, critical: 0 };
export const sum = (c: Counts) => c.info + c.warning + c.critical;
export const totals = (s: Summary) => Object.values(s.kinds).reduce(add, NONE);

/** Newest first, as the server sorts them. */
const order = (a: Happening, b: Happening) => b.at - a.at || (a.source < b.source ? -1 : a.source > b.source ? 1 : a.object < b.object ? -1 : 1);

/** The list as far as it was read. The first answer is asked for again and again, what is older stays as it came. */
export interface Pages {
  events: Happening[];
  next: string | null;
}
/** `first` is the newest answer to the same question, `known` what was on the screen before it. */
export function follow(known: Pages | null, first: Feed): Pages {
  const last = first.events.at(-1);
  if (!known || !last || first.next === null) return { events: first.events, next: first.next };
  const ids = new Set(first.events.map((e) => e.id));
  const older = known.events.filter((e) => !ids.has(e.id) && order(last, e) < 0);
  // So many have come that there may be a hole between the two: from the start again.
  if (!older.length || !known.events.some((e) => ids.has(e.id))) return { events: first.events, next: first.next };
  return { events: [...first.events, ...older], next: known.next };
}
export function addPage(known: Pages, page: Feed): Pages {
  const ids = new Set(known.events.map((e) => e.id));
  return { events: [...known.events, ...page.events.filter((e) => !ids.has(e.id))], next: page.next };
}

export interface Ask {
  bbox: Bounds | null;
  /** Milliseconds. */
  since: number | null;
  kinds?: readonly Kind[];
  level?: Level;
}
/** Over the 180th meridian the west is more than the east. */
export const boxParam = (b: Bounds) => {
  const [w, s, e, n] = onEarth(b).map((v) => +v.toFixed(4)) as Bounds;
  return [w, Math.max(-90, s), e > 180 ? +(e - 360).toFixed(4) : e, Math.min(90, n)].join(',');
};
const params = (a: Ask): Record<string, string> => ({
  ...(a.bbox && { bbox: boxParam(a.bbox) }),
  ...(a.since !== null && { since: new Date(a.since).toISOString() }),
  ...(a.kinds?.length && { kinds: a.kinds.join(',') }),
  ...(a.level && a.level !== 'info' && { severity: a.level }),
});

/** As many as one answer may have. */
export const MOST = 500;
export const getFeed = (a: Ask, limit: number, signal: AbortSignal, after?: string) => api<unknown>(`/events?${new URLSearchParams({ ...params(a), limit: String(limit), ...(after && { after }) })}`, { signal }).then(readFeed);
export const getSummary = (a: Ask, signal: AbortSignal) => api<unknown>(`/events/summary?${new URLSearchParams(params(a))}`, { signal }).then(readSummary);
export const getEventMarks = (a: Ask, zoom: number, signal: AbortSignal) => api<unknown>(`/events/marks?${new URLSearchParams({ ...params(a), zoom: String(zoom) })}`, { signal }).then(readEventMarks);

/**
 * What has come since the last look. The first look has nothing new: the page has just been opened. `from`: the first look did not reach
 * further back, so what is older may only have come into sight.
 */
export const arrived = (known: ReadonlySet<string> | null, now: readonly Happening[], from = -Infinity) => (known ? now.filter((e) => e.at >= from && !known.has(e.id)) : []);

// ------------------------------------------------------------------- near --

export interface NearLayer {
  id: string;
  origin: 'own' | 'map' | 'source';
  name: string;
  count: number;
  objects: { name: string; category: string; position: LngLat; km: number }[];
}
export interface Near {
  layers: NearLayer[];
  /** Not all countries around are ready. */
  partial: boolean;
  /** There are more own layers than one question takes. */
  more: boolean;
}
export function readNear(v: unknown): Near {
  const o = isObject(v) ? v : {};
  return {
    partial: o.partial === true,
    more: o.more_layers === true,
    layers: list(o.layers).map((l) => ({
      id: text(l.id),
      origin: oneOf(l.origin, ['own', 'map', 'source'] as const) ?? 'map',
      name: text(l.name),
      count: number(l.count) ?? 0,
      objects: list(l.objects).flatMap((x) => (isLngLat(x.position) ? [{ name: text(x.name), category: text(x.category), position: x.position, km: number(x.distance_km) ?? 0 }] : [])),
    })),
  };
}
export const getNear = (e: Pick<Happening, 'source' | 'object'>, km: number, layers: readonly string[], lang: string, signal: AbortSignal) =>
  api<unknown>(`/events/${encodeURIComponent(e.source)}/${encodeURIComponent(e.object)}/nearby?${new URLSearchParams({ radius_km: String(km), lang, ...(layers.length && { layers: layers.join(',') }) })}`, { signal }).then(readNear);

// ----------------------------------------------------------- rules, alerts --

export type Area = { polygon: LngLat[] } | { layer: string; radius_km: number };
export interface Watch {
  id: string;
  name: string;
  kinds: Kind[];
  severity: Level;
  area: Area | null;
  enabled: boolean;
  author: string;
  /** The layer of the area is gone or hidden: nothing is compared. */
  layerMissing: boolean;
  /** Events over the limit of alerts of one rule. */
  skipped: number;
}
function area(v: unknown): Area | null {
  if (!isObject(v)) return null;
  if (Array.isArray(v.polygon)) return { polygon: v.polygon.filter(isLngLat) };
  return text(v.layer) ? { layer: text(v.layer), radius_km: number(v.radius_km) ?? 0 } : null;
}
export const readWatches = (v: unknown): Watch[] =>
  list(v).map((w) => ({
    id: text(w.id),
    name: text(w.name),
    kinds: Array.isArray(w.kinds) ? KINDS.filter((k) => (w.kinds as unknown[]).includes(k)) : [],
    severity: oneOf(w.severity, LEVELS) ?? 'info',
    area: area(w.area),
    enabled: w.enabled === true,
    author: text(w.author),
    layerMissing: w.layer_missing === true,
    skipped: number(w.skipped) ?? 0,
  }));
export const getWatches = (signal: AbortSignal) => api<unknown>('/watches', { signal }).then(readWatches);
export type WatchBody = Pick<Watch, 'name' | 'kinds' | 'severity' | 'area'>;
export const saveWatch = (id: string | null, body: Partial<WatchBody> & { enabled?: boolean }) => api(id ? `/watches/${id}` : '/watches', { method: id ? 'PATCH' : 'POST', body });
export const deleteWatch = (id: string) => api(`/watches/${id}`, { method: 'DELETE' });

export interface Alert extends Happening {
  alert: string;
  watch: string;
  /** The id of the rule. */
  rule: string;
  opened: number;
  /** The level has grown since it was opened. */
  raised: number | null;
  ended: number | null;
  acked: { at: number; by: string } | null;
}
export interface Alerts {
  /** Nobody has acknowledged them. */
  open: number;
  alerts: Alert[];
  next: number | null;
  now: number;
}
export const ALERT_STATES = ['open', 'acknowledged', 'all'] as const;
export type AlertState = (typeof ALERT_STATES)[number];
const alert = (a: Record<string, unknown>): Alert[] =>
  happening(a).map((e) => {
    const [ack, acked] = [a.acknowledged, isObject(a.acknowledged) ? timeOf(a.acknowledged.at) : null];
    return { ...e, alert: text(a.id), watch: isObject(a.watch) ? text(a.watch.name) : '', rule: isObject(a.watch) ? text(a.watch.id) : '', opened: timeOf(a.opened) ?? e.at, raised: timeOf(a.raised), ended: timeOf(a.ended), acked: isObject(ack) && acked !== null ? { at: acked, by: text(ack.by) } : null };
  });
export function readAlerts(v: unknown): Alerts {
  const o = isObject(v) ? v : {};
  return { open: number(o.open) ?? 0, alerts: list(o.alerts).flatMap(alert), next: number(o.next), now: nowOf(o) };
}
export const getAlerts = (state: AlertState, limit: number, signal: AbortSignal) => api<unknown>(`/alerts?${new URLSearchParams({ state, limit: String(limit) })}`, { signal }).then(readAlerts);
export const acknowledge = (id: string) => api(`/alerts/${id}/ack`, { method: 'POST' });

/** A side between two vertices goes the short way: over the 180th meridian the server would take it round the earth. */
export const crossesDateLine = (ring: readonly LngLat[]) => ring.some((p, i) => Math.abs(p[0] - ring[(i + 1) % ring.length]![0]) > 180);
