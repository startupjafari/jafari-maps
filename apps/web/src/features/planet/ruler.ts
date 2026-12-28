import type { LngLat } from '@jafari/maps';
import { selfIntersects } from '../../lib/geo';
import { createStore, useStore } from '../../lib/store';
import { angle, azimuth } from './geo';

export const KINDS = ['line', 'area', 'profile', 'crater'] as const;
export type Kind = (typeof KINDS)[number];
/** Outlives the sheet: the figure stays on the map while something else is open. */
export const ruler = createStore<{ kind: Kind; points: readonly LngLat[] }>({ kind: 'line', points: [] });
export const useRuler = () => useStore(ruler, (s) => s);

/** So many points make the figure. */
export const LEAST: Record<Kind, number> = { line: 2, area: 3, profile: 2, crater: 2 };
export const MOST_POINTS = 200;

export function addPoint(p: LngLat) {
  const { kind, points } = ruler.get();
  if (!p.every(Number.isFinite) || points.length >= MOST_POINTS) return;
  // A crater has a middle and an edge; the next press begins another one.
  ruler.set({ points: kind === 'crater' && points.length === 2 ? [p] : [...points, p] });
}
export function setKind(kind: Kind) {
  const { points } = ruler.get();
  ruler.set({ kind, points: kind === 'crater' ? points.slice(0, 2) : points });
}

/** Do two sides cross? Seen from over the middle of the figure: on a flat map every ring around a pole would. */
export function crosses(points: readonly LngLat[]): boolean {
  if (points.length < 4) return false;
  const rad = Math.PI / 180;
  const sum = points.reduce((s, [lon, lat]) => [s[0] + Math.cos(lat * rad) * Math.cos(lon * rad), s[1] + Math.cos(lat * rad) * Math.sin(lon * rad), s[2] + Math.sin(lat * rad)] as [number, number, number], [0, 0, 0] as [number, number, number]);
  const middle: LngLat = [Math.atan2(sum[1], sum[0]) / rad, Math.atan2(sum[2], Math.hypot(sum[0], sum[1])) / rad];
  return selfIntersects(points.map((p) => [angle(middle, p) * Math.sin(azimuth(middle, p) * rad), angle(middle, p) * Math.cos(azimuth(middle, p) * rad)]));
}
