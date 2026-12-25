import type { FillOverlay, LineOverlay, LngLat, PointsOverlay } from '@jafari/maps';
import { type CatalogLayer, isBase, type LayerMarks, ownClasses } from '../../lib/catalog';
import { SINGLE_ZOOM } from '../../lib/grid';
import { layerSign } from '../../lib/icons';
import type { LayerChoices } from '../../lib/nav';
import { painter, textOn } from './paint';
import { markSize } from './rings';

/** Which part of the layer an overlay shows, by the index the map answers with. */
export interface Drawn {
  /** By the index of the mark. Farther than `SINGLE_ZOOM` the marks of all layers are in one overlay, rings.ts. */
  points: PointsOverlay | null;
  lines: LineOverlay | null;
  areas: FillOverlay | null;
  /** Edges of the areas: they are lines, but nobody presses on them. */
  edges: LineOverlay | null;
  /** Index in `lines` and `areas` → index of the shape. */
  lineOf: number[];
  areaOf: number[];
}

/** Rings are at 13. Below the route (20), above the files of the user (3). */
const ORDER = 10;

export function draw(l: CatalogLayer, m: LayerMarks, casing: string): Drawn {
  const paint = painter(l);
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
  const marks = m.grid && m.grid.zoom < SINGLE_ZOOM ? [] : m.marks;
  const colors = marks.map(paint);
  return {
    points: marks.length
      ? {
          type: 'points',
          coordinates: marks.map((x) => x.at),
          colors,
          widths: marks.map(markSize),
          icons: marks.map(() => layerSign(l.icon)),
          color: l.color,
          textColors: colors.map(textOn),
          outline: { color: casing, width: 1.5 },
          order: ORDER + 2,
        }
      : null,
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
