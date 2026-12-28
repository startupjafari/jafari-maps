import type { FillOverlay, LineOverlay, LngLat, PointsOverlay } from '@jafari/maps';
import { newId } from '../../lib/id';
import { nav } from '../../lib/nav';
import { api } from '../../lib/api';
import { dbAll, dbDelete, dbPut } from '../../lib/db';
import { type FeatureCollection, FileError, LIMITS, parseGeoFile } from '../../lib/geofiles';
import { type Role, session } from '../../lib/session';
import { isObject, load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { COLORS } from './store';

/** Areas are washed, not painted over: the map must stay readable. */
const FILL = 0.22;

export interface LayerStyle {
  color: string;
  width: number;
  opacity: number;
}
/** Who sees a layer of the organization: those with the role, and of them only the listed ones if there is a list. Owners see everything. */
export interface LayerAccess {
  role: Exclude<Role, 'owner'>;
  users: string[] | null;
}
export interface UserLayer {
  id: string;
  name: string;
  style: LayerStyle;
  count: number;
  /** Null until a shared layer is first needed. */
  data: FeatureCollection | null;
  created: number;
  /** Absent for a layer of this browser: it is seen here and nowhere else. */
  access?: LayerAccess;
  /** The body it is on; absent for the Earth. */
  body?: string;
}

interface State {
  /** Those of the Earth, for who has signed in. The server has no word for a body, and its users would find craters in their streets:
   *  layers of another body stay in this browser. */
  remote: boolean;
  items: UserLayer[] | null;
  /** The user's choice; without one, browser layers are shown and shared ones are not. */
  shown: Readonly<Record<string, boolean>>;
  error: unknown;
}
const isShownMap = (v: unknown): v is Record<string, boolean> => isObject(v) && Object.values(v).every((x) => typeof x === 'boolean');
export const layers = createStore<State>({ remote: false, items: null, shown: load('shownLayers', isShownMap, {}), error: null });
export const useLayers = <R>(select: (s: State) => R) => useStore(layers, select);
export const isShown = (s: State, id: string) => s.shown[id] ?? !s.remote;

const DEFAULT: LayerStyle = { color: COLORS[1].value, width: 3, opacity: 1 };

/** simplestyle-spec 1.1: other programs read the colours too, and the server
 *  keeps feature properties while it drops unknown top-level members. */
export function readStyle(doc: unknown): LayerStyle {
  const features = isObject(doc) && Array.isArray(doc.features) ? doc.features : [];
  const p = isObject(features[0]) && isObject(features[0].properties) ? features[0].properties : {};
  const color = [p.stroke, p.fill, p['marker-color']].find((c): c is string => typeof c === 'string' && /^#[0-9a-f]{6}$/i.test(c));
  const within = (v: unknown, lo: number, hi: number, or: number) => (typeof v === 'number' && v >= lo && v <= hi ? v : or);
  return {
    color: color?.toLowerCase() ?? DEFAULT.color,
    width: within(p['stroke-width'], 1, 12, DEFAULT.width),
    opacity: within(p['stroke-opacity'], 0.1, 1, DEFAULT.opacity),
  };
}

export function styled(data: FeatureCollection, s: LayerStyle) {
  return {
    type: 'FeatureCollection' as const,
    features: data.features.map((f) => ({
      ...f,
      properties: {
        ...f.properties,
        ...(f.geometry.type === 'Point'
          ? { 'marker-color': s.color, stroke: s.color }
          : { stroke: s.color, ...(f.geometry.type === 'Polygon' ? { fill: s.color, 'fill-opacity': +(s.opacity * FILL).toFixed(2) } : {}) }),
        'stroke-width': s.width,
        'stroke-opacity': s.opacity,
      },
    })),
  };
}

interface RemoteInfo {
  id: string;
  name: string;
  features: number;
  created: string;
  access?: LayerAccess;
}
const fromInfo = (i: RemoteInfo): UserLayer => ({ id: i.id, name: i.name, count: i.features, created: Date.parse(i.created), style: DEFAULT, data: null, access: i.access });

export async function loadLayers() {
  const { user, status } = session.get();
  if (status === 'loading') return;
  const { body } = nav.get();
  const same = () => session.get().user?.id === user?.id && nav.get().body === body;
  const remote = !!user && !body;
  layers.set({ remote, items: null, error: null });
  try {
    const items = remote ? (await api<RemoteInfo[]>('/layers')).map(fromInfo) : (await dbAll<UserLayer>()).filter((l) => (l.body ?? null) === body);
    if (!same()) return;
    layers.set({ items: items.sort((a, b) => b.created - a.created) });
    const s = layers.get();
    await Promise.all(items.filter((l) => isShown(s, l.id)).map((l) => ensureData(l.id)));
  } catch (error) {
    if (same()) layers.set({ error });
  }
}
let owner: string | null | undefined;
session.subscribe(() => {
  const { user, status } = session.get();
  if (status === 'loading' || owner === (user?.id ?? null)) return;
  owner = user?.id ?? null;
  void loadLayers();
});
let world = nav.get().body;
nav.subscribe(() => {
  const { body } = nav.get();
  if (body === world) return;
  world = body;
  void loadLayers();
});

const replace = (l: UserLayer) => layers.set({ items: (layers.get().items ?? []).map((x) => (x.id === l.id ? l : x)) });

/** A shared layer is downloaded when it is first needed, not with the list. */
export async function ensureData(id: string): Promise<(UserLayer & { data: FeatureCollection }) | null> {
  const l = layers.get().items?.find((x) => x.id === id);
  if (!l) return null;
  if (l.data) return { ...l, data: l.data };
  const doc = await api<unknown>(`/layers/${id}`);
  // Another client may have written it: the same checks as for a file.
  const full = { ...l, data: parseGeoFile(JSON.stringify(doc)), style: readStyle(doc) };
  replace(full);
  return full;
}

export async function addLayer(name: string, data: FeatureCollection, style?: LayerStyle, access?: LayerAccess): Promise<UserLayer> {
  const n = layers.get().items?.length ?? 0;
  const draft = {
    name: name.trim().slice(0, 120) || '—',
    count: data.features.length,
    data,
    style: style ?? { ...DEFAULT, color: COLORS[(n + 1) % COLORS.length]!.value },
  };
  let layer: UserLayer;
  if (layers.get().remote) {
    const made = await api<RemoteInfo>('/layers', { method: 'POST', body: { ...styled(data, draft.style), name: draft.name, ...(access && { access }) } });
    layer = { ...draft, id: made.id, created: Date.parse(made.created), access: made.access };
  } else {
    const { body } = nav.get();
    layer = { ...draft, id: newId(), created: Date.now(), ...(body && { body }) };
    await dbPut(layer);
  }
  layers.set({ items: [layer, ...(layers.get().items ?? [])] });
  setShown(layer.id, true);
  return layer;
}

export async function updateLayer(next: UserLayer & { data: FeatureCollection }) {
  if (layers.get().remote) await api(`/layers/${next.id}`, { method: 'PUT', body: { ...styled(next.data, next.style), name: next.name } });
  else await dbPut(next);
  replace(next);
}

export async function setAccess(l: UserLayer, access: LayerAccess) {
  const made = await api<RemoteInfo>(`/layers/${l.id}`, { method: 'PATCH', body: { access } });
  const now = layers.get().items?.find((x) => x.id === l.id);
  if (now) replace({ ...now, access: made.access ?? access });
}

export async function deleteLayer(id: string) {
  if (layers.get().remote) await api(`/layers/${id}`, { method: 'DELETE' });
  else await dbDelete(id);
  layers.set({ items: (layers.get().items ?? []).filter((l) => l.id !== id) });
  const { [id]: _, ...shown } = layers.get().shown;
  save('shownLayers', shown);
  layers.set({ shown });
}

export function setShown(id: string, on: boolean) {
  const shown = { ...layers.get().shown, [id]: on };
  save('shownLayers', shown);
  layers.set({ shown });
}
export async function importFile(file: File): Promise<UserLayer> {
  if (file.size > LIMITS.bytes) throw new FileError('too_big');
  const text = await file.text();
  const data = parseGeoFile(text);
  const doc = text.trimStart().startsWith('{') ? JSON.parse(text) : null;
  const colored = isObject(doc) && /"(stroke|fill|marker-color)"/.test(text.slice(0, 5000));
  return addLayer(file.name.replace(/\.(geo)?json$|\.gpx$|\.kml$/i, '') || file.name, data, colored ? readStyle(doc) : undefined);
}

/** One layer is up to three overlays: areas under lines under points. */
export function overlaysOf(l: UserLayer): { fill: FillOverlay | null; line: LineOverlay | null; points: PointsOverlay | null } {
  const [lines, polygons, points]: [LngLat[][], LngLat[][][], LngLat[]] = [[], [], []];
  for (const { geometry: g } of l.data?.features ?? [])
    if (g.type === 'Point') points.push(g.coordinates);
    else if (g.type === 'LineString') lines.push(g.coordinates);
    else {
      polygons.push(g.coordinates);
      lines.push(...g.coordinates);
    }
  const { color, width, opacity } = l.style;
  return {
    fill: polygons.length ? { type: 'fill', coordinates: polygons, color, opacity: opacity * FILL, order: 1 } : null,
    line: lines.length ? { type: 'line', coordinates: lines, color, width, opacity, order: 2 } : null,
    points: points.length
      ? { type: 'points', coordinates: points, color, width: width + 6, opacity, order: 3, outline: { color: '#080b12', width: 1.5 } }
      : null,
  };
}
