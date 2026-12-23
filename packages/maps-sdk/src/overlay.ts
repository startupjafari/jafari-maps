import { parseColor } from './color.js';
import type { ClusterOptions, LngLat, Overlay } from './types.js';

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
  cluster: { radius: number; maxZoom: number; minPoints: number; textColor: Float32Array } | null;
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
    cluster: o.type === 'points' && o.cluster ? grouping(o.cluster === true ? {} : o.cluster) : null,
  };
}

function grouping(c: ClusterOptions): NonNullable<FlatOverlay['cluster']> {
  const within = (name: string, v: number, low: number, high: number) => {
    if (!(v >= low && v <= high)) throw new TypeError(`cluster.${name} must be between ${low} and ${high}`);
    return v;
  };
  return {
    radius: within('radius', c.radius ?? 48, 1, 512),
    maxZoom: Math.floor(within('maxZoom', c.maxZoom ?? 16, 0, 22)),
    minPoints: Math.ceil(within('minPoints', c.minPoints ?? 2, 2, 1000)),
    textColor: parseColor(c.textColor ?? '#ffffff'),
  };
}
