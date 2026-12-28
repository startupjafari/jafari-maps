import type { Bounds, LngLat, PointsOverlay, Theme } from '@jafari/maps';
import { type CatalogLayer, isBase, type LayerMarks, type Mark } from '../../lib/catalog';
import { onEarth } from '../../lib/geo';
import { layerSign } from '../../lib/icons';
import { cellOf, cellPx, fromWorld, type Grid, SINGLE_ZOOM, toWorld, worldPx } from '../../lib/grid';
import { paler, painter, textOn } from './paint';

export type { Grid };

/** Marks of one cell become one ring however many layers there are, so the cell depends on the zoom only: an overview is sparser. */
export const amongAt = (zoom: number) => (zoom <= 5 ? 2 : 1);
/** A lone object moves less than the radius of its mark: the mark still covers the place. */
const NUDGE = 10;
const EDGE = 1.5;
const GAP = 2;

const SIGN = 24;
export const markSize = (m: Mark) => Math.min(64, Math.max(8, m.size ?? SIGN));
const markRadius = (m: Mark) => markSize(m) / 2 + EDGE;

/** Outer radius: ten times more objects are a step larger; an overview has larger rings than a street. */
export function ringRadius(n: number, { zoom, among }: Grid): number {
  const scale = 1.1 - 0.018 * (clamp(zoom, 4, 14) - 4);
  return Math.min((15 + 3.7 * Math.log10(Math.max(1, n))) * scale, (cellPx(among) - GAP) / 2);
}

/** Objects of one layer in a ring. `by`: how many of each category, as far as it is known. */
export interface Part {
  layer: string;
  n: number;
  by: Record<string, number>;
}
export interface Ring {
  at: LngLat;
  n: number;
  /** Outer, CSS pixels. */
  r: number;
  bounds: Bounds;
  parts: Part[];
  /** All of it is this group of one place. */
  one?: { layer: string; mark: Mark };
}
export interface Gathered {
  rings: Ring[];
  /** By layer and mark: where a lone object stands, or `null` for what is in a ring. */
  lone: Record<string, (LngLat | null)[]>;
}

/** A lone object among the rings. */
export interface Single {
  layer: string;
  mark: Mark;
  at: LngLat;
}
export const singlesOf = (layers: Readonly<Record<string, readonly Mark[]>>, lone: Gathered['lone']): Single[] =>
  Object.entries(layers).flatMap(([layer, marks]) => marks.flatMap((mark, i) => (lone[layer]?.[i] ? [{ layer, mark, at: lone[layer][i] }] : [])));
/** When the map takes it into a ring. */
export const asRing = ({ layer, mark: m, at }: Single): Ring => ({ at, n: 1, r: markRadius(m), bounds: boxOf(m), parts: [{ layer, n: 1, by: kindsOf(m) }] });

const boxOf = (m: Mark): Bounds => m.bounds ?? [m.at[0], m.at[1], m.at[0], m.at[1]];
const kindsOf = (m: Mark): Record<string, number> => m.by ?? (m.n === 1 && m.category ? { [m.category]: 1 } : {});

const clamp = (v: number, low: number, high: number) => (low > high ? (low + high) / 2 : Math.min(high, Math.max(low, v)));

interface Item {
  layer: string;
  index: number;
  mark: Mark;
  x: number;
  y: number;
}
interface Cell {
  left: number;
  top: number;
  right: number;
  bottom: number;
  items: Item[];
}

/**
 * All marks of a cell of the grid become one ring, whatever layers they are of. A few lone objects that have room beside each other
 * stay themselves. Every cell is arranged from nothing but its own marks, so a move of the map changes nothing.
 */
export function gather(layers: Readonly<Record<string, readonly Mark[]>>, grid: Grid): Gathered {
  const ids = Object.keys(layers).sort();
  const lone: Gathered['lone'] = Object.fromEntries(ids.map((id) => [id, layers[id]!.map((m) => m.at)]));
  if (grid.zoom >= SINGLE_ZOOM) return { rings: [], lone };
  const world = worldPx(grid.zoom);
  const side = cellPx(grid.among);
  const last = Math.ceil(world / side) - 1;
  const cells = new Map<string, Cell>();
  const cellAt = (cx: number, cy: number): Cell => {
    const key = `${cx} ${cy}`;
    let c = cells.get(key);
    if (!c) cells.set(key, (c = { left: cx * side, top: cy * side, right: Math.min(world, (cx + 1) * side), bottom: Math.min(world, (cy + 1) * side), items: [] }));
    return c;
  };
  for (const layer of ids)
    layers[layer]!.forEach((mark, index) => {
      const [x, y] = toWorld(mark.at, world);
      cellAt(...cellOf(mark.at, grid)).items.push({ layer, index, mark, x, y });
    });
  // The world ends inside of the last cells. What has no room there goes to the neighbour, which then reaches the end of the world.
  const narrow = (c: Cell) => {
    const size = Math.min(c.right - c.left, c.bottom - c.top);
    return size < side && !standing(c) && 2 * ringRadius(total(c.items), grid) + GAP > size;
  };
  for (const [key, c] of [...cells]) {
    const [cx, cy] = key.split(' ').map(Number) as [number, number];
    if ((cx !== last && cy !== last) || !narrow(c)) continue;
    const [dx, dy] = [c.right - c.left < side && cx > 0 ? 1 : 0, c.bottom - c.top < side && cy > 0 ? 1 : 0];
    if (!dx && !dy) continue;
    const to = cellAt(cx - dx, cy - dy);
    to.items.push(...c.items);
    [to.right, to.bottom] = [Math.max(to.right, c.right), Math.max(to.bottom, c.bottom)];
    cells.delete(key);
  }
  const rings: Ring[] = [];
  for (const c of cells.values()) {
    const { items } = c;
    const apart = standing(c);
    if (apart) {
      items.forEach((i, k) => (lone[i.layer]![i.index] = fromWorld(...apart[k]!, world)));
      continue;
    }
    const n = total(items);
    const r = ringRadius(n, grid);
    const mean = (of: 'x' | 'y') => items.reduce((s, i) => s + i[of] * i.mark.n, 0) / n;
    const parts = new Map<string, Part>();
    let bounds: Bounds | null = null;
    for (const { layer, index, mark: m } of items) {
      lone[layer]![index] = null;
      bounds = around(bounds, boxOf(m));
      const p = parts.get(layer) ?? { layer, n: 0, by: none() };
      parts.set(layer, p);
      p.n += m.n;
      for (const [id, k] of Object.entries(kindsOf(m))) p.by[id] = (p.by[id] ?? 0) + k;
    }
    rings.push({ at: fromWorld(inside(mean('x'), c.left, c.right, r), inside(mean('y'), c.top, c.bottom, r), world), n, r, bounds: bounds!, parts: [...parts.values()], ...(items.length === 1 && items[0]!.mark.id && { one: { layer: items[0]!.layer, mark: items[0]!.mark } }) });
  }
  return { rings, lone };
}

const total = (items: readonly Item[]) => items.reduce((s, i) => s + i.mark.n, 0);
/** Categories have any names, `constructor` too. */
const none = (): Record<string, number> => Object.create(null) as Record<string, number>;
const inside = (v: number, from: number, to: number, r: number) => clamp(v, from + r + GAP / 2, to - r - GAP / 2);

/** Places of the lone objects of a cell when they stay themselves. */
function standing({ items, left, top, right, bottom }: Cell): [number, number][] | null {
  // The order in which the server sends the marks says nothing.
  items.sort((a, b) => (a.layer < b.layer ? -1 : a.layer > b.layer ? 1 : a.x - b.x || a.y - b.y));
  if (items.some((i) => i.mark.n > 1)) return null;
  return beside(items, (i, x, y) => {
    const r = markRadius(i.mark);
    const [dx, dy] = [inside(x, left, right, r) - i.x, inside(y, top, bottom, r) - i.y];
    const k = Math.min(1, NUDGE / Math.hypot(dx, dy));
    return [i.x + dx * k, i.y + dy * k];
  });
}

/** Places of the items beside each other, none far from its own; `null`: they have no room. `keep` holds an item near its place. */
function beside(items: readonly Item[], keep: (i: Item, x: number, y: number) => [number, number]): [number, number][] | null {
  // More than these never fit, and pairs of hundreds would take long.
  if (items.length > 12) return null;
  const put = items.map((i) => keep(i, i.x, i.y));
  for (let round = 0; round < 24; round++) {
    let free = true;
    for (let a = 1; a < put.length; a++)
      for (let b = 0; b < a; b++) {
        const [p, q] = [put[a]!, put[b]!];
        const need = markRadius(items[a]!.mark) + markRadius(items[b]!.mark) + GAP;
        const d = Math.hypot(p[0] - q[0], p[1] - q[1]);
        if (d >= need - 0.01) continue;
        free = false;
        // On one place: to the sides.
        const [ux, uy] = d > 0.01 ? [(p[0] - q[0]) / d, (p[1] - q[1]) / d] : [1, 0];
        const step = (need - d) / 2 + 0.05;
        put[a] = keep(items[a]!, p[0] + ux * step, p[1] + uy * step);
        put[b] = keep(items[b]!, q[0] - ux * step, q[1] - uy * step);
      }
    if (free) return put;
  }
  return null;
}

/** The smallest box around both: over the 180th meridian when that is the shorter way, and then its east is more than 180. */
function around(a: Bounds | null, b: Bounds): Bounds {
  if (!a) return b;
  const boxes = [0, 360, -360].map((turn): Bounds => [Math.min(a[0], b[0] + turn), Math.min(a[1], b[1]), Math.max(a[2], b[2] + turn), Math.max(a[3], b[3])]);
  return onEarth(boxes.reduce((x, y) => (y[2] - y[0] < x[2] - x[0] ? y : x)));
}

/** Rings the map drew as one because they met on the screen. */
export function together(rings: readonly Ring[]): Pick<Ring, 'at' | 'n' | 'bounds' | 'parts'> | null {
  const [first, ...rest] = rings;
  if (!first) return null;
  if (!rest.length) return first;
  const parts = new Map<string, Part>();
  for (const p of rings.flatMap((r) => r.parts)) {
    const sum = parts.get(p.layer) ?? { layer: p.layer, n: 0, by: none() };
    parts.set(p.layer, sum);
    sum.n += p.n;
    for (const [id, k] of Object.entries(p.by)) sum.by[id] = (sum.by[id] ?? 0) + k;
  }
  return { at: first.at, n: rings.reduce((s, r) => s + r.n, 0), bounds: rings.map((r) => r.bounds).reduce((a, b) => around(a, b)), parts: [...parts.values()] };
}

// ---------------------------------------------------------------- colours --

/** Layers whose objects are marks, as `LayersOnMap` draws them. */
export const hasMarks = (l: CatalogLayer) => !isBase(l) && !l.statistics && l.geometry !== 'raster';

/** Layers that are on and have marks at this zoom, as the map shows them: with one of them a ring is made of categories. */
export const ringLayers = (list: readonly CatalogLayer[], shown: Readonly<Record<string, LayerMarks>>, on: (l: CatalogLayer) => boolean) => list.filter((l) => hasMarks(l) && on(l) && Object.hasOwn(shown, l.id));

/** For categories without a colour of their own. Neighbours differ for the colour-blind too (worst pair ΔE 10.1 and 11.8); a ring has
 *  gaps between the parts and names under the mouse, so nothing hangs on the colour alone. */
const HUES: Record<Theme, readonly string[]> = {
  dark: ['#338ced', '#e76624', '#00a888', '#d28e05', '#e24d8b', '#0aac23', '#9887ef', '#eb6263'],
  light: ['#257de0', '#f47230', '#00b894', '#c08000', '#ee7fac', '#008a17', '#6a4ce2', '#ec4647'],
};
/** Apart from the slate of the city layer and from the track. */
const OTHER: Record<Theme, string> = { dark: '#a9b3c1', light: '#9aa1ab' };

/** Layers with more categories than there are hues: the most frequent ones in the world have them, in the order of the catalogue. */
const FREQUENT = new Map<string, readonly string[]>([
  ['shops', ['supermarket', 'convenience', 'specialty_food', 'clothes', 'electronics', 'home', 'beauty', 'other_shop']],
  ['city', ['post', 'police', 'fire_station', 'community', 'worship', 'toilets', 'drinking_water', 'cemetery']],
  ['tourism', ['attraction', 'historic', 'museum', 'monument', 'artwork', 'viewpoint', 'theatre', 'natural_sight']],
]);

/** By a fixed place, not by the size: a category has one colour in every ring. After the eighth there are no more hues. */
export function categoryColor(l: Pick<CatalogLayer, 'id' | 'categories' | 'color'>, id: string, theme: Theme): string {
  const i = l.categories.findIndex((c) => c.id === id);
  if (i < 0) return OTHER[theme];
  const own = l.categories[i]!.color;
  // A layer that colours only some of its categories gives the others its own colour, as to lone objects.
  if (own || l.categories.length === 1 || l.categories.some((c) => c.color)) return own ?? l.color;
  return HUES[theme][FREQUENT.get(l.id)?.indexOf(id) ?? i] ?? OTHER[theme];
}

/** A coloured part of a ring; without `layer` and `category` it is the rest. */
export interface Slice {
  layer: string | null;
  category: string | null;
  color: string;
  n: number;
}

/**
 * What a ring is made of, in the order of the catalogue. With several layers on the map a part is a layer, with one a category of it.
 * `layers` are those on the map.
 */
export function slices(parts: readonly Part[], layers: readonly CatalogLayer[], theme: Theme): Slice[] {
  if (layers.length !== 1)
    return layers.flatMap((l) => {
      const n = parts.find((p) => p.layer === l.id)?.n ?? 0;
      return n ? [{ layer: l.id, category: null, color: l.color, n }] : [];
    });
  const [l] = layers as [CatalogLayer];
  const p = parts.find((x) => x.layer === l.id);
  if (!p) return [];
  const known = l.categories.flatMap((c) => (p.by[c.id] ? [{ layer: l.id, category: c.id, color: categoryColor(l, c.id, theme), n: p.by[c.id]! }] : []));
  // A server that does not count categories: the layer as it is.
  if (!known.length) return [{ layer: l.id, category: null, color: l.color, n: p.n }];
  const rest = p.n - known.reduce((s, k) => s + k.n, 0);
  return rest > 0 ? [...known, { layer: null, category: null, color: OTHER[theme], n: rest }] : known;
}

const MOST = 7;
/** No more parts than a small ring can show: with many of them the largest keep their colours, the others are the rest. */
function kept(all: readonly Slice[], theme: Theme): Set<Slice> {
  const own = all.filter((s) => s.color !== OTHER[theme]);
  if (own.length + Number(own.length < all.length) <= MOST) return new Set(own);
  return new Set(own.sort((a, b) => b.n - a.n).slice(0, MOST - 1));
}
/** All parts by themselves, each with the colour it has in the ring. */
export function asDrawn(all: readonly Slice[], theme: Theme): Slice[] {
  const own = kept(all, theme);
  return all.map((s) => (own.has(s) ? s : { ...s, color: OTHER[theme] }));
}
export function fold(all: readonly Slice[], theme: Theme): Slice[] {
  const keep = kept(all, theme);
  const own = all.filter((s) => keep.has(s));
  const rest = all.reduce((s, x) => s + (keep.has(x) ? 0 : x.n), 0);
  return rest > 0 ? [...own, { layer: null, category: null, color: OTHER[theme], n: rest }] : own;
}

export interface Look {
  theme: Theme;
  /** Tokens, #rrggbb or #rgb. */
  surface: string;
  track: string;
  text: string;
  /** Around the lone marks. */
  casing: string;
}
/** The map shows through a little; the number keeps a contrast of 4.5 over anything. */
const GLASS = 'd9';
/** A built stylesheet writes #ffffff as #fff. */
const long = (hex: string) => (hex.length === 4 ? `#${[...hex.slice(1)].map((c) => c + c).join('')}` : hex);

/** Opacity of every layer next to the most opaque one: the common part is that of the whole overlay, and changing it draws nothing anew. */
export function sharesOf(opacity: readonly number[]): { most: number; shares: number[] } {
  const most = Math.max(0, ...opacity);
  return { most, shares: opacity.map((v) => (most > 0 ? v / most : 1)) };
}

/** As many as the map takes. */
const COLORS = 255;

/**
 * All marks of all layers, so that the map can take one into another: the rings, then the lone ones. `shareOf`: opacity of a layer, 0..1.
 */
export function drawRings(rings: readonly Ring[], singles: readonly Single[], layers: readonly CatalogLayer[], look: Look, shareOf: (layer: string) => number): PointsOverlay | null {
  const all = [...rings, ...singles.map(asRing)];
  if (!all.length) return null;
  const colors: string[] = [];
  const places = new Map<string, number>();
  const color = (s: Slice) => {
    const text = paler(s.color, s.layer ? shareOf(s.layer) : 1);
    const known = places.get(text);
    if (known !== undefined) return known;
    // The last place is for all that did not get one.
    const next = colors.length < COLORS - 1 ? text : OTHER[look.theme];
    const i = places.get(next) ?? colors.push(next) - 1;
    places.set(next, i);
    return i;
  };
  const parts = all.map((r) => {
    // One arc for a colour.
    const arcs = new Map<number, number>();
    for (const s of fold(slices(r.parts, layers, look.theme), look.theme)) arcs.set(color(s), (arcs.get(color(s)) ?? 0) + s.n);
    return [...arcs].map(([color, count]) => ({ color, count }));
  });
  const looks = new Map(layers.map((l) => [l.id, { paint: painter(l), sign: layerSign(l.icon), share: shareOf(l.id) }]));
  const lone = singles.map(({ layer, mark }) => {
    const l = looks.get(layer);
    const color = l?.paint(mark) ?? OTHER[look.theme];
    return { color: paler(color, l?.share ?? 1), ink: paler(textOn(color), l?.share ?? 1), sign: l?.sign ?? '' };
  });
  const surface = long(look.surface);
  return {
    type: 'points',
    coordinates: all.map((r) => r.at),
    counts: all.map((r) => r.n),
    colors: [...rings.map(() => surface), ...lone.map((l) => l.color)],
    widths: [...rings.map((r) => 2 * r.r), ...singles.map((s) => markSize(s.mark))],
    icons: [...rings.map(() => ''), ...lone.map((l) => l.sign)],
    textColor: look.text,
    textColors: [...rings.map(() => look.text), ...lone.map((l) => l.ink)],
    color: surface,
    outline: { color: look.casing, width: EDGE },
    // Above the lines and the areas of the layers.
    order: 13,
    rings: { parts, colors, background: `${surface}${GLASS}`, track: look.track },
  };
}

// ------------------------------------------------------- under the mouse --

export interface Card {
  title: string;
  rows: { color: string; name: string; count: string; share: string }[];
  /** What did not fit. */
  more: string | null;
}
interface Words {
  title: string;
  other: string;
  number(v: number): string;
  more(v: number): string;
  name(s: Slice): string;
}
const ROWS = 8;
const NBSP = '\u00A0';
export function cardOf(n: number, all: readonly Slice[], w: Words): Card {
  // What has no name stays the last.
  const sorted = [...all].sort((a, b) => Number(!a.layer) - Number(!b.layer) || b.n - a.n);
  const share = (v: number) => {
    const p = (v / n) * 100;
    return p < 1 ? `<${NBSP}1${NBSP}%` : `${w.number(v < n ? Math.min(99, Math.round(p)) : 100)}${NBSP}%`;
  };
  return {
    title: w.title,
    rows: sorted.slice(0, ROWS).map((s) => ({ color: s.color, name: s.layer ? w.name(s) : w.other, count: w.number(s.n), share: share(s.n) })),
    more: sorted.length > ROWS ? w.more(sorted.length - ROWS) : null,
  };
}
