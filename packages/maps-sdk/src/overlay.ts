import type { LngLat, Overlay } from './types.js';

/** `#rgb`, `#rrggbb` or `#rrggbbaa` to 0..1 components. */
export function parseColor(text: string, opacity = 1): Float32Array {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(text);
  if (!m) throw new TypeError(`Not a colour: ${text}`);
  let h = m[1]!;
  if (h.length === 3) h = [...h].map((c) => c + c).join('');
  const v = [0, 2, 4, 6].map((i) => (i < h.length ? parseInt(h.slice(i, i + 2), 16) / 255 : 1));
  v[3]! *= Math.min(Math.max(opacity, 0), 1);
  return Float32Array.from(v);
}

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
}

const isPoint = (v: unknown): v is LngLat => Array.isArray(v) && typeof v[0] === 'number';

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
    width: o.type === 'fill' ? 0 : (o.width ?? (o.type === 'line' ? 4 : 10)),
    outlineColor: o.outline ? parseColor(o.outline.color, o.opacity) : new Float32Array(4),
    outline: o.outline?.width ?? 0,
    order: Math.round(o.order ?? 0),
  };
}
