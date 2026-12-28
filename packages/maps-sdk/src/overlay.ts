import { parseColor } from './color.js';
import type { ClusterOptions, FillOverlay, LineOverlay, LngLat, PointsOverlay, RingOptions } from './types.js';

export { parseColor };

export interface FlatOverlay {
  kind: number;
  coords: Float64Array;
  parts: Uint32Array;
  polygons: Uint32Array;
  color: Float32Array;
  width: number;
  outlineColor: Float32Array;
  outline: number;
  order: number;
  /** Radius, deepest zoom, fewest points, then the colour of the number. */
  /** Looks of single parts; lists are empty or complete. */
  style: { counts: Uint32Array; colors: Uint8Array; widths: Float32Array; icons: Uint8Array; names: string[]; ink: Float32Array; inks: Uint8Array } | null;
  cluster: { radius: number; maxZoom: number; minPoints: number; textColor: Float32Array } | null;
  labels: { names: string[]; ink: Float32Array } | null;
  rings: { ends: Uint32Array; partColors: Uint8Array; partCounts: Uint32Array; colors: Uint8Array; background: Float32Array; track: Float32Array } | null;
}

const isPoint = (v: unknown): v is LngLat => Array.isArray(v) && typeof v[0] === 'number';

/** What the engine takes as points, lines and areas. */
type Overlay = LineOverlay | FillOverlay | PointsOverlay;

/** Checks an overlay and flattens it for the engine. */
export function flatten(o: Overlay): FlatOverlay {
  let polygons: LngLat[][][];
  if (o.type === 'points') polygons = [[o.coordinates]];
  else if (o.type === 'line') polygons = [isPoint(o.coordinates[0]) ? [o.coordinates as LngLat[]] : (o.coordinates as LngLat[][])];
  else if (o.type === 'fill') polygons = isPoint(o.coordinates[0]?.[0]) ? [o.coordinates as LngLat[][]] : (o.coordinates as LngLat[][][]);
  else throw new TypeError(`Unknown overlay type: ${(o as { type: string }).type}`);
  const parts = polygons.flat();
  const coords = new Float64Array(parts.reduce((n, p) => n + p.length * 2, 0));
  let i = 0;
  for (const part of parts) {
    for (const p of part) {
      if (!Number.isFinite(p[0]) || !Number.isFinite(p[1])) throw new TypeError('An overlay coordinate is not a number');
      coords[i++] = p[0];
      coords[i++] = p[1];
    }
  }
  return {
    kind: { line: 0, fill: 1, points: 2 }[o.type],
    coords,
    parts: Uint32Array.from(parts, (p) => p.length),
    polygons: Uint32Array.from(polygons, (p) => p.length),
    color: parseColor(o.color, o.opacity),
    width: o.type === 'fill' ? 0 : (o.width ?? (o.type === 'line' ? 4 : o.icons ? 22 : 10)),
    outlineColor: o.outline ? parseColor(o.outline.color, o.opacity) : new Float32Array(4),
    outline: o.outline?.width ?? 0,
    order: Math.round(o.order ?? 0),
    style: styling(o, o.type === 'points' ? o.coordinates.length : o.type === 'line' ? parts.length : polygons.length),
    cluster: o.type === 'points' && o.cluster ? grouping(o.cluster === true ? {} : o.cluster, o.textColor) : null,
    labels: o.type === 'points' && o.labels ? naming(o.labels, o) : null,
    rings: o.type === 'points' && o.rings ? composing(o.rings, o) : null,
  };
}

/** Layers of thousands of points come anew with every move of the map: few colours and names repeat many times. */
function styling(o: Overlay, n: number): FlatOverlay['style'] {
  const p = o.type === 'points' ? o : null;
  if (!o.colors && !p?.counts && !p?.widths && !p?.icons && !p?.textColors) return null;
  const list = <T>(name: string, v: readonly T[] | undefined): readonly T[] => {
    if (v && v.length !== n) throw new TypeError(`${name} has ${v.length} entries for ${n}`);
    return v ?? [];
  };
  const number = (name: string, low: number, high: number) => (v: number) => {
    if (!(v >= low && v <= high)) throw new TypeError(`An entry of ${name} is not a number from ${low} to ${high}`);
    return v;
  };
  const known = new Map<string, Uint8Array>();
  const paint = (name: string, v: readonly string[] | undefined) => {
    const out = new Uint8Array(list(name, v).length * 4);
    v?.forEach((text, i) => {
      let c = known.get(text);
      if (!c) known.set(text, (c = bytes(text, o.opacity)));
      out.set(c, i * 4);
    });
    return out;
  };
  const names: string[] = [];
  const places = new Map<string, number>([['', 0]]);
  const icons = Uint8Array.from(list('icons', p?.icons), (name) => {
    let at = places.get(name);
    if (at === undefined) {
      // More than 255 different names cannot all be known ones.
      at = names.length < 255 ? names.push(name) : 0;
      places.set(name, at);
    }
    return at;
  });
  return {
    counts: Uint32Array.from(list('counts', p?.counts), number('counts', 0, 0xffffffff)),
    colors: paint('colors', o.colors),
    widths: Float32Array.from(list('widths', p?.widths), number('widths', 0, 512)),
    icons,
    names,
    ink: parseColor(p?.textColor ?? '#ffffff', o.opacity),
    inks: paint('textColors', p?.textColors),
  };
}

function naming(labels: readonly string[], o: Extract<Overlay, { type: 'points' }>): NonNullable<FlatOverlay['labels']> {
  if (labels.length !== o.coordinates.length) throw new TypeError(`labels has ${labels.length} entries for ${o.coordinates.length}`);
  return { names: Array.from(labels, String), ink: o.labelColor ? parseColor(o.labelColor, o.opacity) : new Float32Array(0) };
}

const bytes = (color: string, opacity?: number) => Uint8Array.from(parseColor(color, opacity), (v) => Math.round(v * 255));

function composing(r: RingOptions, o: Extract<Overlay, { type: 'points' }>): NonNullable<FlatOverlay['rings']> {
  const n = o.coordinates.length;
  if (o.cluster) throw new TypeError('rings and cluster exclude each other');
  if (!o.counts) throw new TypeError('rings need counts');
  if (r.parts.length !== n) throw new TypeError(`rings.parts has ${r.parts.length} entries for ${n}`);
  if (r.colors.length > 255) throw new TypeError('rings.colors has more than 255 entries');
  const total = r.parts.reduce((s, p) => s + p.length, 0);
  const out = { ends: new Uint32Array(n), partColors: new Uint8Array(total), partCounts: new Uint32Array(total) };
  let at = 0;
  r.parts.forEach((parts, i) => {
    for (const { color, count } of parts) {
      if (!(Number.isInteger(color) && color >= 0 && color < r.colors.length)) throw new TypeError(`rings.colors has no entry ${color}`);
      if (!(count >= 0 && count <= 0xffffffff)) throw new TypeError('A count in rings.parts is not a number from 0 to 4294967295');
      out.partColors[at] = color;
      out.partCounts[at++] = count;
    }
    out.ends[i] = at;
  });
  const colors = new Uint8Array(r.colors.length * 4);
  r.colors.forEach((c, i) => colors.set(bytes(c, o.opacity), i * 4));
  return { ...out, colors, background: parseColor(r.background, o.opacity), track: parseColor(r.track, o.opacity) };
}

function grouping(c: ClusterOptions, ink = '#ffffff'): NonNullable<FlatOverlay['cluster']> {
  const within = (name: string, v: number, low: number, high: number) => {
    if (!(v >= low && v <= high)) throw new TypeError(`cluster.${name} must be between ${low} and ${high}`);
    return v;
  };
  return {
    radius: within('radius', c.radius ?? 48, 1, 512),
    maxZoom: Math.floor(within('maxZoom', c.maxZoom ?? 16, 0, 22)),
    minPoints: Math.ceil(within('minPoints', c.minPoints ?? 2, 2, 1000)),
    textColor: parseColor(c.textColor ?? ink),
  };
}
