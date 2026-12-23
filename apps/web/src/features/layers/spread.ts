import type { LngLat } from '@jafari/maps';
import type { Mark } from '../../lib/catalog';

/** Marks were gathered by the server on a grid fixed to the world: at this whole zoom, for so many layers together. */
export interface Grid {
  zoom: number;
  among: number;
}

/** The same rule as `cell_px` in crates/maps-server/src/catalog/marks.rs. */
const cellPx = (among: number) => Math.round(96 * Math.sqrt(Math.min(12, Math.max(1, among))));
/** From here the server gives every object by itself, and it stands where it is. */
const SINGLE_ZOOM = 17;
/** A lone object moves less than the radius of its mark: the mark still covers the place. */
const NUDGE = 10;
const RING = 1.5;
const GAP = 2;

export const SIGN = 24;
export const markSize = (m: Mark) => (m.n > 1 ? SIGN : Math.min(64, Math.max(8, m.size ?? SIGN)));
/** As the engine draws it: a number needs room. */
export function markRadius(m: Mark): number {
  if (m.n === 1) return markSize(m) / 2 + RING;
  const digits = String(m.n).length;
  const text = digits + Math.floor((digits - 1) / 3);
  return Math.max((text * 12 * 0.65) / 2 + 6, 12 + 3 * Math.log10(m.n), SIGN / 2) + RING;
}

const clamp = (v: number, low: number, high: number) => (low > high ? (low + high) / 2 : Math.min(high, Math.max(low, v)));
const DEG = Math.PI / 180;

interface Item {
  layer: number;
  index: number;
  n: number;
  r: number;
  x: number;
  y: number;
}

/**
 * Where to draw the marks so that groups lie neither on each other nor on lone objects. Every cell is arranged by itself, from
 * nothing but its own marks, so a move of the map changes nothing.
 */
export function spread(layers: readonly (readonly Mark[])[], { zoom, among }: Grid): LngLat[][] {
  const out = layers.map((marks) => marks.map((m) => m.at));
  if (zoom >= SINGLE_ZOOM) return out;
  const world = 512 * 2 ** zoom;
  const side = cellPx(among);
  const cells = new Map<string, Item[]>();
  layers.forEach((marks, layer) =>
    marks.forEach((m, index) => {
      const x = ((m.at[0] + 180) / 360) * world;
      const y = (0.5 - Math.asinh(Math.tan(clamp(m.at[1], -85.05, 85.05) * DEG)) / (2 * Math.PI)) * world;
      const cell = `${Math.floor(x / side)} ${Math.floor(y / side)}`;
      const item: Item = { layer, index, n: m.n, r: markRadius(m), x, y };
      const list = cells.get(cell);
      if (list) list.push(item);
      else cells.set(cell, [item]);
    }),
  );
  for (const [cell, items] of cells) {
    const [left, top] = cell.split(' ').map((v) => Number(v) * side) as [number, number];
    const inside = (v: number, from: number, r: number) => clamp(v, from + r + GAP / 2, from + side - r - GAP / 2);
    const put: Item[] = [];
    // Lone objects first: they say where a thing is. Then groups, the largest nearest to its place.
    for (const i of items.sort((a, b) => Number(a.n > 1) - Number(b.n > 1) || b.n - a.n || a.layer - b.layer)) {
      const [x, y] = [inside(i.x, left, i.r), inside(i.y, top, i.r)];
      if (i.n === 1) {
        i.x = clamp(x, i.x - NUDGE, i.x + NUDGE);
        i.y = clamp(y, i.y - NUDGE, i.y + NUDGE);
      } else [i.x, i.y] = free(x, y, i.r, put, (px, py) => [inside(px, left, i.r), inside(py, top, i.r)]);
      put.push(i);
      out[i.layer]![i.index] = [(i.x / world) * 360 - 180, Math.atan(Math.sinh((0.5 - i.y / world) * 2 * Math.PI)) / DEG];
    }
  }
  return out;
}

const STEPS = 16;
/** The nearest free place around, else the one with the most room. */
function free(x: number, y: number, r: number, put: readonly Item[], keep: (x: number, y: number) => [number, number]): [number, number] {
  // How deep the mark would lie in another one.
  const depth = (px: number, py: number) => put.reduce((d, o) => Math.max(d, r + o.r + GAP - Math.hypot(px - o.x, py - o.y)), 0);
  let best: [number, number] = [x, y];
  let least = depth(x, y);
  for (let ring = 6; least > 0 && ring <= 336; ring += 6)
    for (let k = 0; k < STEPS && least > 0; k++) {
      const a = (k / STEPS) * 2 * Math.PI;
      const at = keep(x + ring * Math.cos(a), y + ring * Math.sin(a));
      const d = depth(...at);
      if (d < least - 1e-6) [best, least] = [at, d];
    }
  return best;
}
