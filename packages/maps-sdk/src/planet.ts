import type { Engine } from './engine.js';
import type { DatasetInfo, FrameName, PlanetLayer, WorldId } from './types.js';

/** In the order of the engine. */
export const FRAMES: readonly FrameName[] = ['main', 'north', 'south'];

/** The frame of a tile: the engine adds 128 to its zoom for the north and 256 for the south. */
export const frameOf = (zoom: number): FrameName => FRAMES[zoom >> 7]!;

/** What a tile of the map or of the heights is asked for with. */
export const frameQuery = (zoom: number): string => (zoom >> 7 ? `?frame=${frameOf(zoom)}` : '');

/** The radius of another body, 0 for the Earth. */
export function radiusOf(d: DatasetInfo): number {
  if (!d.body) return 0;
  const { radius } = d.body;
  if (!(Number.isFinite(radius) && radius > 0)) throw new TypeError('The radius of a body is a number of metres');
  return radius;
}

/** Which of the worlds that see each other the map is of; `null`: none of them. */
export function worldOf(d: DatasetInfo): WorldId | null {
  const id = d.body?.id ?? 'earth';
  return id === 'earth' || id === 'moon' ? id : null;
}

/** The first thing a new engine is told. */
export function pushBody(e: Engine, d: DatasetInfo): void {
  const radius = radiusOf(d);
  if (!radius) return;
  e.set_body(radius);
  for (const [n, f] of FRAMES.entries()) if (n && d.frames?.includes(f)) e.add_frame(n, d.max_zoom);
}

/** The deepest zoom with heights, in the order of the engine. */
export const heightZooms = ({ terrain: t }: DatasetInfo): readonly number[] => FRAMES.map((f) => t?.max_zooms?.[f] ?? t?.max_zoom ?? 0);

/** After `set_terrain`. A frame without tiles of the map has no heights either. */
export function pushHeights(e: Engine, d: DatasetInfo): void {
  if (!radiusOf(d) || !d.terrain) return;
  const deepest = heightZooms(d);
  for (const [n, f] of FRAMES.entries()) {
    if (n && d.frames?.includes(f) && d.terrain.frames?.includes(f)) e.add_terrain_frame(n, deepest[n]!);
  }
}

export interface FlatLayer {
  /** Full address; `zoom` also carries the frame. */
  url(zoom: number, x: number, y: number): string;
  zooms: Int8Array;
  opacity: number;
  order: number;
}

/** Checks a layer. The API key goes with every request, so only the own server is asked. */
export function checkLayer(l: PlanetLayer, baseUrl: string, page = globalThis.location?.href): FlatLayer {
  if (typeof l.url !== 'function') throw new TypeError('url is a function of frame, z, x and y');
  const zooms = Int8Array.from(FRAMES.flatMap((f) => {
    const z = l.frames?.[f];
    if (!z) return [-1, -1];
    const good = [z.min_zoom, z.max_zoom].every((v) => Number.isInteger(v) && v >= 0 && v <= 22) && z.min_zoom <= z.max_zoom;
    if (!good) throw new TypeError('Zooms of a frame are whole numbers from 0 to 22');
    return [z.min_zoom, z.max_zoom];
  }));
  const first = FRAMES.findIndex((f) => l.frames?.[f]);
  if (first < 0) throw new TypeError('A layer has at least one frame');
  const opacity = l.opacity ?? 1;
  if (!Number.isFinite(opacity)) throw new TypeError('An opacity is a number from 0 to 1');
  const home = new URL(`${baseUrl.replace(/\/+$/, '')}/`, page);
  const url = (zoom: number, x: number, y: number) => {
    const full = new URL(l.url(frameOf(zoom), zoom & 31, x, y), home);
    if (full.origin !== home.origin) throw new TypeError(`Pictures come only from ${home.origin}`);
    return full.href;
  };
  url(first * 128 + zooms[first * 2]!, 0, 0);
  return { url, zooms, opacity: Math.min(Math.max(opacity, 0), 1), order: Math.round(l.order ?? 0) };
}

/** The same addresses: nothing has to be loaded again. */
export function sameFiles(a: FlatLayer, b: FlatLayer): boolean {
  return a.zooms.every((v, i) => v === b.zooms[i] && (i % 2 > 0 || v < 0 || a.url(i * 64 + v, 0, 0) === b.url(i * 64 + v, 0, 0)));
}
