import type { FillOverlay, LineOverlay, LngLat, PointsOverlay } from '@jafari/maps';
import { type CatalogLayer, isBase, type LayerMarks, type Mark, ownClasses } from '../../lib/catalog';
import { layerSign } from '../../lib/icons';
import type { LayerChoices } from '../../lib/nav';
import { markSize } from './spread';

/** Which part of the layer an overlay shows, by the index the map answers with. */
export interface Drawn {
  /** Marks with dark signs and with white ones: a map has one colour of signs for an overlay. */
  points: { overlay: PointsOverlay; of: number[] }[];
  lines: LineOverlay | null;
  areas: FillOverlay | null;
  /** Edges of the areas: they are lines, but nobody presses on them. */
  edges: LineOverlay | null;
  /** Index in `lines` and `areas` → index of the shape. */
  lineOf: number[];
  areaOf: number[];
}

const channel = (hex: string, i: number) => {
  const v = parseInt(hex.slice(i, i + 2), 16) / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
};
const light = (hex: string) => 0.2126 * channel(hex, 1) + 0.7152 * channel(hex, 3) + 0.0722 * channel(hex, 5);
const DARK = '#000000';
const WHITE = '#ffffff';
/** Black or white, whichever is easier to read: one of the two always has a contrast of 4.58 or more. */
export const textOn = (color: string) => (light(color) + 0.05 >= Math.sqrt(1.05 * 0.05) ? DARK : WHITE);

/** Below the route (20), above the files of the user (3). */
const ORDER = 10;

export function draw(l: CatalogLayer, m: LayerMarks, casing: string, at: readonly LngLat[] = m.marks.map((x) => x.at)): Drawn {
  const byKind = new Map(l.categories.map((c) => [c.id, c.color]));
  const paint = (x: { color: string | null; category: string | null }) => x.color ?? (x.category && byKind.get(x.category)) ?? l.color;
  const lineOf: number[] = [];
  const areaOf: number[] = [];
  const lines: LngLat[][] = [];
  const areas: LngLat[][][] = [];
  const rings: LngLat[][] = [];
  const ringColors: string[] = [];
  m.shapes.forEach((s, i) => {
    for (const line of s.lines) {
      lines.push(line);
      lineOf.push(i);
    }
    for (const area of s.areas) {
      areas.push(area);
      areaOf.push(i);
      for (const ring of area) {
        rings.push(ring);
        ringColors.push(paint(s));
      }
    }
  });
  const sign = layerSign(l.icon);
  const colors = m.marks.map((x) => (x.n > 1 ? l.color : paint(x)));
  const inked = (ink: string) => m.marks.flatMap((_, i) => (textOn(colors[i]!) === ink ? [i] : []));
  return {
    points: [DARK, WHITE].flatMap((ink) => {
      const of = inked(ink);
      if (!of.length) return [];
      const pick = <T>(f: (x: Mark, i: number) => T) => of.map((i) => f(m.marks[i]!, i));
      const overlay: PointsOverlay = {
        type: 'points',
        coordinates: pick((_, i) => at[i]!),
        counts: pick((x) => x.n),
        colors: pick((_, i) => colors[i]!),
        widths: pick(markSize),
        icons: pick((x) => (x.n > 1 ? '' : sign)),
        color: l.color,
        textColor: ink,
        outline: { color: casing, width: 1.5 },
        order: ORDER + 2,
      };
      return [{ overlay, of }];
    }),
    lines: lines.length ? { type: 'line', coordinates: lines, colors: lineOf.map((i) => paint(m.shapes[i]!)), color: l.color, width: 5, outline: { color: casing, width: 1.5 }, order: ORDER + 1 } : null,
    areas: areas.length ? { type: 'fill', coordinates: areas, colors: areaOf.map((i) => paint(m.shapes[i]!)), color: l.color, opacity: 0.3, order: ORDER } : null,
    edges: rings.length ? { type: 'line', coordinates: rings, colors: ringColors, color: l.color, width: 2, order: ORDER } : null,
    lineOf,
    areaOf,
  };
}

/** What the map itself shows of its classes: parts turned down by the user, and points a layer already shows with its own marks. */
export function classOpacity(list: readonly CatalogLayer[], choices: LayerChoices, drawn: Readonly<Record<string, LayerMarks>>, opacityOf: (l: CatalogLayer) => number): Record<string, number> {
  const out: Record<string, number> = {};
  // The ground of a park stays when the sights are on.
  const ground = new Set(list.filter(isBase).flatMap(ownClasses));
  for (const l of list) {
    if (l.origin !== 'map') continue;
    const choice = choices[l.id];
    // Until the marks are here, and where the layer has none, the map keeps its own.
    const v = isBase(l) ? (choice === false ? 0 : opacityOf(l)) : choice && drawn[l.id]?.marks.length ? 0 : 1;
    for (const c of ownClasses(l)) if (isBase(l) || !ground.has(c)) out[c] = Math.min(out[c] ?? 1, v);
  }
  return out;
}
