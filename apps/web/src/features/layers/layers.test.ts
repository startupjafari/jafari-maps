import { describe, expect, it } from 'vitest';
import { joinMarks, NO_MARKS, readCatalog, readMarks } from '../../lib/catalog';
import { MarkCache, widen } from './cache';
import { classOpacity, dashes, draw } from './draw';
import { textOn } from './paint';

const marks = (n: number) => ({ ...NO_MARKS, total: n });

describe('the cache of marks', () => {
  const view = { bbox: [76, 43, 77, 44] as [number, number, number, number], zoom: 12 };
  it('serves a small move from what is loaded, and nothing beyond', () => {
    const c = new MarkCache();
    c.put('a', { bbox: widen(view.bbox), zoom: 12 }, marks(1));
    expect(c.find('a', view)?.total).toBe(1);
    expect(c.find('a', { ...view, bbox: [76.2, 43.2, 77.2, 44.2] })?.total).toBe(1);
    expect(c.find('a', { ...view, bbox: [76.5, 43, 77.5, 44] })).toBeNull();
  });
  it('keeps zooms and versions apart', () => {
    const c = new MarkCache();
    c.put('a v1', view, marks(1));
    expect(c.find('a v2', view)).toBeNull();
    expect(c.find('a v1', { ...view, zoom: 13 })).toBeNull();
  });
  it('forgets what was used least', () => {
    const c = new MarkCache(2);
    c.put('a', view, marks(1));
    c.put('b', view, marks(2));
    c.find('a', view);
    c.put('c', view, marks(3));
    expect([c.find('a', view)?.total, c.find('b', view), c.find('c', view)?.total]).toEqual([1, null, 3]);
  });
  it('goes over the 180th meridian', () => {
    const c = new MarkCache();
    c.put('a', { bbox: widen([178, -19, 182, -15]), zoom: 6 }, marks(1));
    expect(c.find('a', { bbox: [-179, -18, -178, -16], zoom: 6 })?.total).toBe(1);
    expect(c.find('a', { bbox: [-170, -18, -169, -16], zoom: 6 })).toBeNull();
    const one = { ...NO_MARKS, total: 1, repeatedAll: 5 };
    expect(joinMarks({ a: one, b: one }, { a: { ...one, partial: true } }, { zoom: 3, among: 2 })).toEqual({ a: { ...one, total: 2, repeated: 0, partial: true }, b: one });
  });
  it('takes a group that came with both sides of the 180th meridian once, the fuller one', () => {
    const side = (...m: object[]) => readMarks({ layers: { a: { total: 1, marks: m } } });
    // A cell of 136 px at zoom 0 is 95 degrees.
    const [east, west] = [side({ at: [20, 10], n: 990, bounds: [0, 0, 20, 20] }, { at: [170, 10], n: 5 }), side({ at: [22, 11], n: 1000, bounds: [0, 0, 21, 20] }, { at: [-170, 10], id: 'n1' })];
    const grid = { zoom: 0, among: 2 };
    expect(joinMarks(east, west, grid).a!.marks.map((m) => m.n).sort((a, b) => a - b)).toEqual([1, 5, 1000]);
    // One by one: only the same objects are repeated.
    const lone = [side({ at: [180, 1], id: 'n1' }), side({ at: [180, 1], id: 'n1' }, { at: [180, 1], id: 'n2' })] as const;
    expect(joinMarks(...lone, { zoom: 17, among: 1 }).a!.marks.map((m) => m.id)).toEqual(['n1', 'n2']);
  });
  it('joins the sides of an area that is cut at the 180th meridian', () => {
    const box = (w: number, e: number) => [[[w, 1], [e, 1], [e, 2], [w, 1]]];
    const side = (...areas: number[][][][]) => readMarks({ layers: { a: { total: 1, shapes: [{ type: 'area', id: 'n1', coordinates: areas }] } } });
    const grid = { zoom: 5, among: 1 };
    const areas = (x: ReturnType<typeof side>, y: ReturnType<typeof side>) => joinMarks(x, y, grid).a!.shapes.map((s) => s.areas);
    expect(areas(side(box(179, 180)), side(box(-180, -179)))).toEqual([[box(179, 180), box(-180, -179)]]);
    // A whole one that came twice stays one.
    expect(areas(side(box(179, 180), box(-180, -179)), side(box(179, 180), box(-180, -179)))).toEqual([[box(179, 180), box(-180, -179)]]);
  });
  it('does not leave the world', () => {
    expect(widen([-179, -84, 179, 84])).toEqual([-180, -85.0511, 180, 85.0511]);
  });
});

describe('drawing', () => {
  const { layers } = readCatalog({
    layers: [
      { id: 'food', origin: 'map', geometry: 'point', classes: ['cafe', 'poi_other', 'lake'], color: '#ea580c', icon: 'utensils', categories: [{ id: 'cafe', color: '#112233' }] },
      { id: 'water', origin: 'map', geometry: 'area', classes: ['lake', 'river'] },
    ],
  });
  const food = layers[0]!;
  const m = readMarks({ layers: { food: { total: 38, marks: [{ at: [76, 43], n: 1, id: 'n1', category: 'cafe' }, { at: [77, 43], n: 37, bounds: [76, 42, 78, 44] }] } } });
  it('gives the map one value for every point', () => {
    // A dark mark has a white sign, a light one a black one.
    const two = readMarks({ layers: { food: { marks: [{ at: [76, 43], id: 'n1', category: 'cafe' }, { at: [77, 43], id: 'n2' }] } } }).food!;
    const near = { colors: ['#112233', '#ea580c'], icons: ['food', 'food'], widths: [24, 24], textColors: ['#ffffff', '#000000'] };
    expect(draw(food, two, '#ffffff').points).toMatchObject(near);
    expect(draw(food, { ...two, grid: { zoom: 17, among: 1 } }, '#ffffff').points).toMatchObject(near);
    expect(draw(food, { ...two, grid: { zoom: 16, among: 1 } }, '#ffffff').points, 'farther they are among the rings').toBeNull();
  });
  it('draws a forecast in dashes that are as long at any zoom', () => {
    const { layers: [storms] } = readCatalog({ layers: [{ id: 'storms', origin: 'source', geometry: 'point', categories: [{ id: 'behind', color: '#112233' }, { id: 'ahead', color: '#112233', dashed: true }] }] });
    const line = [[60, 10], [70, 10]];
    const two = readMarks({ layers: { storms: { total: 1, shapes: ['behind', 'ahead'].map((id) => ({ type: 'line', id, category: id, coordinates: [line] })) } } }).storms!;
    const counts = [3, 4].map((zoom) => {
      const { lines } = draw(storms!, { ...two, grid: { zoom, among: 1 } }, '#ffffff');
      expect(lines!.coordinates[0]).toEqual(line);
      return lines!.coordinates.length - 1;
    });
    // Ten degrees are 114 px at zoom 3: five dashes of 10 px with 14 px between them.
    expect(counts).toEqual([5, 10]);
    const [first, second] = dashes(line as [number, number][], 3);
    expect(first![0]).toEqual([60, 10]);
    expect(second![0]![0]).toBeCloseTo(60 + (24 / 4096) * 360, 6);
    expect(dashes([], 3)).toEqual([]);
  });
  it('writes on a colour so that it reads', () => {
    const part = (c: string, i: number) => {
      const v = parseInt(c.slice(i, i + 2), 16) / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    };
    const light = (c: string) => 0.2126 * part(c, 1) + 0.7152 * part(c, 3) + 0.0722 * part(c, 5);
    for (let i = 0; i < 4096; i++) {
      const c = `#${[...i.toString(16).padStart(3, '0')].map((x) => x + x).join('')}`;
      const [a, b] = [light(c), light(textOn(c))].sort((x, y) => y - x) as [number, number];
      expect((a + 0.05) / (b + 0.05), c).toBeGreaterThanOrEqual(4.5);
    }
  });
  it('hides twins of the marks only when the marks are there', () => {
    const at = (choices: Parameters<typeof classOpacity>[1], drawn: Parameters<typeof classOpacity>[2]) => classOpacity(layers, choices, drawn, () => 0.5);
    expect(at({ food: true }, {})).toEqual({ cafe: 1, lake: 0.5, river: 0.5 });
    expect(at({ food: true }, m)).toMatchObject({ cafe: 0 });
    expect(at({ food: true }, { food: NO_MARKS })).toMatchObject({ cafe: 1 });
    expect(at({ food: true }, m).lake, 'a class of the ground is not taken by marks').toBe(0.5);
    expect(at({ water: false }, m)).toEqual({ cafe: 1, lake: 0, river: 0 });
  });
});
