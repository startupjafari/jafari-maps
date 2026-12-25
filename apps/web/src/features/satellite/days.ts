import type { LngLat } from '@jafari/maps';
import type { Half } from '../../lib/nav';
import type { CatalogLayer, LayerRaster, PictureDay, PictureVersion } from '../../lib/catalog';

/** The chosen day while the server keeps it, otherwise the one it shows by itself. */
export function dayOf(r: Pick<LayerRaster, 'versions' | 'version'> | null, version: string | undefined): PictureVersion | null {
  const all = r?.versions ?? [];
  return all.find((v) => v.version === version) ?? all.find((v) => v.current) ?? all.find((v) => v.version === r?.version) ?? all[0] ?? null;
}

/** As the address has it: `2026-07-10`. */
export const dateOf = (v: Pick<PictureVersion, 'at'>) => new Date(v.at).toISOString().slice(0, 10);

/** The version of a date; a server that has none answers with the last one before it, or with its first one. */
export function onDate(r: Pick<LayerRaster, 'versions'> | null, day: string | undefined): PictureVersion | null {
  const all = [...(r?.versions ?? [])].sort((a, b) => b.at - a.at);
  if (!day) return null;
  return all.find((v) => dateOf(v) <= day) ?? all.at(-1) ?? null;
}

export type Shown =
  /** `exact`: made on the chosen day; otherwise the nearest earlier one. */
  | { is: 'day'; day: PictureDay; exact: boolean }
  /** The place was photographed only later. */
  | { is: 'later'; first: PictureDay }
  | { is: 'nothing' };

/** What the server shows at a place for the chosen day: its last picture that is not newer. `days`: of the place, newest first. */
export function shownAt(days: readonly PictureDay[], chosen: number): Shown {
  const day = days.find((d) => d.at <= chosen);
  if (day) return { is: 'day', day, exact: day.at === chosen };
  const first = days.at(-1);
  return first ? { is: 'later', first } : { is: 'nothing' };
}

/** Metres of the ground in one point of the picture, whose tiles have 256 of them. */
export const metresPerPixel = (lat: number, zoom: number) => (156_543.034 * Math.cos((lat * Math.PI) / 180)) / 2 ** zoom;

const inside = ([x, y]: LngLat, b: LayerRaster['bbox']) => x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
export const covers = (r: LayerRaster, p: LngLat) => inside(p, r.bbox);
/** The deepest zoom there is at a place. */
export const deepest = (r: LayerRaster, p: LngLat, zoom: number | null = null) => zoom ?? (r.detail && inside(p, r.detail.bbox) ? Math.max(r.maxZoom, r.detail.maxZoom) : r.maxZoom);

/** The map draws a picture from two zooms before its first one; its tiles are one zoom deeper than the map. */
export const seenFrom = (r: LayerRaster) => Math.max(0, r.minZoom - 2);

export const isPicture = (l: CatalogLayer) => l.theme === 'satellite' && l.geometry === 'raster' && !!l.raster && !l.raster.times.length && !l.closed && l.status !== 'empty';

export type Seen = Shown | { is: 'loading' } | { is: 'failed' } | { is: 'outside' } | { is: 'whole'; at: number };
/** Of what day the picture in the middle of the map really is. */
export function seenAt(l: CatalogLayer, day: PictureVersion | null, at: LngLat, { data, error }: { data?: PictureDay[]; error: unknown }): Seen | null {
  const r = l.raster!;
  if (!day) return null;
  if (!covers(r, at)) return { is: 'outside' };
  if (!r.places) return { is: 'whole', at: day.at };
  if (error) return { is: 'failed' };
  return data ? shownAt(data, day.at) : { is: 'loading' };
}

export interface OfHalf {
  layer: CatalogLayer;
  day: PictureVersion;
}
/** The two pictures of a comparison: the right one is that of the map, the left one is added to it. */
export interface Pair {
  at: number;
  left: OfHalf;
  right: OfHalf;
}

/** What the address asks for, with the usual in place of what this server does not have: the same source, its earliest day. */
export function pairOf(all: readonly CatalogLayer[], right: OfHalf | null, at: number | null, halves: readonly [Half, Half] | null): Pair | null {
  if (at === null || !right) return null;
  const asked = all.find((l) => l.id === halves?.[0].layer && isPicture(l));
  const layer = asked ?? right.layer;
  const day = onDate(layer.raster, asked ? halves?.[0].day : undefined) ?? earliest(layer);
  return day && { at, left: { layer, day }, right };
}
export const earliest = (l: CatalogLayer) => l.raster?.versions.reduce((a, b) => (b.at < a.at ? b : a), l.raster.versions[0]!) ?? null;
