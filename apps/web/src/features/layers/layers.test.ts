import { describe, expect, it } from 'vitest';
import { joinMarks, type Mark, NO_MARKS, readCatalog, readMarks } from '../../lib/catalog';
import { MarkCache, widen } from './cache';
import { classOpacity, draw, textOn } from './draw';
import { markRadius, spread } from './spread';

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
    expect(joinMarks({ a: one, b: one }, { a: { ...one, partial: true } })).toEqual({ a: { ...one, total: 2, repeated: 0, partial: true }, b: one });
  });
  it('does not leave the world', () => {
    expect(widen([-179, -84, 179, 84])).toEqual([-180, -85.0511, 180, 85.0511]);
  });
});

describe('marks are moved apart', () => {
  const grid = { zoom: 14, among: 4 };
  const world = 512 * 2 ** 14;
  const px = ([lon, lat]: readonly [number, number]) => [((lon + 180) / 360) * world, (0.5 - Math.asinh(Math.tan((lat * Math.PI) / 180)) / (2 * Math.PI)) * world] as const;
  const at = (x: number, y: number): [number, number] => [(x / world) * 360 - 180, (Math.atan(Math.sinh((0.5 - y / world) * 2 * Math.PI)) * 180) / Math.PI];
  const mark = (x: number, y: number, n = 1): Mark => ({ at: at(x, y), n, id: n === 1 ? 'n1' : null, name: '', category: null, color: null, size: null, bounds: null });
  // The corner of a cell of 192 px somewhere in the middle of the world.
  const [X, Y] = [192 * 30000, 192 * 15000];
  const layers = Array.from({ length: 4 }, (_, l) =>
    Array.from({ length: 6 }, (_, i) => mark(X + 192 * (i % 3) + ((l * 37 + i * 61) % 190), Y + 192 * Math.floor(i / 3) + ((l * 53 + i * 17) % 190), 2 + ((l * 7 + i) % 40))),
  );

  it('so that no group lies on another, not even across cells', () => {
    const out = spread(layers, grid);
    const all = out.flatMap((l, i) => l.map((p, k) => ({ p: px(p), r: markRadius(layers[i]![k]!) })));
    for (const [i, a] of all.entries()) for (const b of all.slice(0, i)) expect(Math.hypot(a.p[0] - b.p[0], a.p[1] - b.p[1])).toBeGreaterThan(a.r + b.r);
  });
  it('the same way in every window', () => {
    const whole = spread(layers, grid);
    // Only the first column of cells is loaded, in another order.
    const part = spread(layers.map((l) => [l[3]!, l[0]!]), grid);
    part.forEach((l, i) => expect(l).toEqual([whole[i]![3], whole[i]![0]]));
  });
  it('and a lone object still covers its place', () => {
    const lone = [[mark(X + 1, Y + 1)], [mark(X + 3, Y + 3, 9)]];
    const [[a], [b]] = spread(lone, grid) as [[[number, number]], [[number, number]]];
    expect(Math.hypot(px(a)[0] - X - 1, px(a)[1] - Y - 1)).toBeLessThan(markRadius(lone[0]![0]!) + 2);
    expect(Math.hypot(px(a)[0] - px(b)[0], px(a)[1] - px(b)[1])).toBeGreaterThan(markRadius(lone[0]![0]!) + markRadius(lone[1]![0]!));
    expect(spread(lone, { ...grid, zoom: 17 })).toEqual(lone.map((l) => l.map((m) => m.at)));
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
    // A dark mark has a white sign, a light one a black number: two overlays, each with its own marks.
    const [black, white] = draw(food, m.food!, '#ffffff').points;
    expect(black).toMatchObject({ of: [1], overlay: { counts: [37], colors: ['#ea580c'], icons: [''], widths: [24], textColor: '#000000' } });
    expect(white).toMatchObject({ of: [0], overlay: { counts: [1], colors: ['#112233'], icons: ['food'], widths: [24], textColor: '#ffffff' } });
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
