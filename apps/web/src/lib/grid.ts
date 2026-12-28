import type { LngLat } from '@jafari/maps';

/** Marks were gathered by the server on a grid fixed to the world: at this whole zoom, with cells of this size. */
export interface Grid {
  zoom: number;
  among: number;
}

/** From here the server gives every object by itself, and it stands where it is. */
export const SINGLE_ZOOM = 17;
/** The same rule as `cell_px` in crates/maps-server/src/catalog/marks.rs. */
export const cellPx = (among: number) => Math.round(96 * Math.sqrt(Math.min(12, Math.max(1, among))));
export const worldPx = (zoom: number) => 512 * 2 ** zoom;

const DEG = Math.PI / 180;
export function toWorld([lon, lat]: LngLat, world: number): [number, number] {
  const y = Math.asinh(Math.tan(Math.min(85.05, Math.max(-85.05, lat)) * DEG)) / (2 * Math.PI);
  return [((lon + 180) / 360) * world, (0.5 - y) * world];
}
export const fromWorld = (x: number, y: number, world: number): LngLat => [(x / world) * 360 - 180, Math.atan(Math.sinh((0.5 - y / world) * 2 * Math.PI)) / DEG];

/** Column and row. The last ones are narrower: the world is not a whole number of cells. */
export function cellOf(p: LngLat, { zoom, among }: Grid): [number, number] {
  const world = worldPx(zoom);
  const side = cellPx(among);
  const last = Math.ceil(world / side) - 1;
  const [x, y] = toWorld(p, world);
  return [Math.min(last, Math.floor(x / side)), Math.min(last, Math.floor(y / side))];
}
