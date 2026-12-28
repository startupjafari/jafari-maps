import { describe, expect, it } from 'vitest';
import { type CatalogLayer, type Mark, readCatalog, readMarks } from '../../lib/catalog';
import { amongAt, asDrawn, asRing, cardOf, categoryColor, drawRings, fold, gather, type Part, ringLayers, ringRadius, type Ring, sharesOf, singlesOf, slices, together } from './rings';

const Z = 14;
const world = 512 * 2 ** Z;
const px = ([lon, lat]: readonly [number, number]) => [((lon + 180) / 360) * world, (0.5 - Math.asinh(Math.tan((lat * Math.PI) / 180)) / (2 * Math.PI)) * world] as const;
const at = (x: number, y: number): [number, number] => [(x / world) * 360 - 180, (Math.atan(Math.sinh((0.5 - y / world) * 2 * Math.PI)) * 180) / Math.PI];
const mark = (x: number, y: number, n = 1, o: Partial<Mark> = {}): Mark => ({ at: at(x, y), n, id: n === 1 ? 'n1' : null, name: '', category: null, color: null, size: null, bounds: null, by: null, ...o });
const far = (a: readonly [number, number], b: readonly [number, number]) => Math.hypot(px(a)[0] - px(b)[0], px(a)[1] - px(b)[1]);
const grid = { zoom: Z, among: 1 };
// The corner of a cell of 96 px somewhere in the middle of the world.
const [X, Y] = [96 * 60000, 96 * 30000];

const catalog = (layers: object[]): CatalogLayer[] => readCatalog({ layers }).layers;
const kinds = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `k${i}`, names: { ru: `Вид ${i}` } }));

describe('gathering', () => {
  const layers = Object.fromEntries(
    Array.from({ length: 6 }, (_, l) => [`l${l}`, Array.from({ length: 9 }, (_, i) => mark(X + 96 * (i % 3) + ((l * 37 + i * 61) % 95), Y + 96 * Math.floor(i / 3) + ((l * 53 + i * 17) % 95), 1 + 10 ** ((l + i) % 7)))]),
  );
  it('makes one ring of a cell, and rings never lie on each other', () => {
    const { rings, lone } = gather(layers, grid);
    expect(rings).toHaveLength(9);
    expect(rings.reduce((s, r) => s + r.n, 0)).toBe(Object.values(layers).flat().reduce((s, m) => s + m.n, 0));
    for (const r of rings) expect(r.parts.reduce((s, p) => s + p.n, 0)).toBe(r.n);
    for (const [i, a] of rings.entries()) for (const b of rings.slice(0, i)) expect(far(a.at, b.at)).toBeGreaterThan(a.r + b.r);
    expect(Object.values(lone).flat().every((p) => p === null)).toBe(true);
  });
  it('is the same in every window, in any order', () => {
    const whole = gather(layers, grid).rings.map((r) => r.at);
    // Only the first column of cells is loaded.
    const part = gather(Object.fromEntries(Object.entries(layers).reverse().map(([id, l]) => [id, [l[6]!, l[0]!, l[3]!]])), grid);
    expect(part.rings).toHaveLength(3);
    for (const r of part.rings) expect(whole.some((p) => far(p, r.at) < 1e-3)).toBe(true);
  });
  it('leaves a few lone objects where they are', () => {
    const two = { a: [mark(X + 30, Y + 30)], b: [mark(X + 44, Y + 33)] };
    const { rings, lone } = gather(two, grid);
    expect(rings).toEqual([]);
    const [a, b] = [lone.a![0]!, lone.b![0]!];
    expect(far(a, b)).toBeGreaterThan(27);
    for (const [p, m] of [[a, two.a[0]!], [b, two.b[0]!]] as const) expect(far(p, m.at)).toBeLessThanOrEqual(10.001);
  });
  it('gathers lone ones that have no room, with their categories and their box', () => {
    const [ring, ...more] = gather({ a: [mark(X + 40, Y + 40, 1, { category: 'cafe' })], b: [mark(X + 41, Y + 40)], c: [mark(X + 40, Y + 41)] }, grid).rings;
    expect(more).toEqual([]);
    expect(ring).toMatchObject({ n: 3, parts: [{ layer: 'a', n: 1, by: { cafe: 1 } }, { layer: 'b', n: 1, by: {} }, { layer: 'c', n: 1 }] });
    expect(ring!.bounds[2] - ring!.bounds[0]).toBeCloseTo(360 / world, 9);
  });
  it('leaves every object alone near the ground', () => {
    const l = { a: [mark(X, Y), mark(X, Y)] };
    expect(gather(l, { zoom: 17, among: 1 })).toEqual({ rings: [], lone: { a: l.a.map((m) => m.at) } });
  });
  it('keeps rings inside of the world, whose last cell is narrow', () => {
    for (const zoom of [1, 2, 3, 4, 5, 6, 9]) {
      const g = { zoom, among: amongAt(zoom) };
      const size = 512 * 2 ** zoom;
      const degrees = 360 / size;
      const east = (n: number, from: number): Mark => ({ ...mark(0, 0, n), at: [180 - from * degrees, 10], bounds: [180 - (from + 1) * degrees, 9, 180 - (from - 1) * degrees, 11] });
      const side = zoom <= 5 ? 136 : 96;
      const { rings } = gather({ a: [east(500_000, 2), east(7, (size % side) + 20), { ...east(90_000, 2), at: [-179.9, 10], bounds: null }] }, g);
      expect(rings.reduce((s, r) => s + r.n, 0)).toBe(590_007);
      const x = (r: Ring) => ((r.at[0] + 180) / 360) * size;
      for (const r of rings) {
        expect(x(r) - r.r, `zoom ${zoom}`).toBeGreaterThanOrEqual(0);
        expect(x(r) + r.r, `zoom ${zoom}`).toBeLessThanOrEqual(size);
        expect(r.bounds[2] - r.bounds[0]).toBeLessThan(180);
      }
      for (const [i, a] of rings.entries()) for (const b of rings.slice(0, i)) {
        const d = Math.abs(x(a) - x(b));
        expect(Math.min(d, size - d), `zoom ${zoom}`).toBeGreaterThan(a.r + b.r);
      }
    }
  });
  it('counts categories of any name', () => {
    const [ring] = gather({ a: [mark(X + 40, Y + 40, 5, { by: { constructor: 3, toString: 2 } as Record<string, number> }), mark(X + 41, Y + 40, 4, { by: { constructor: 4 } as Record<string, number> })] }, grid).rings;
    expect(Object.entries(ring!.parts[0]!.by)).toEqual([['constructor', 7], ['toString', 2]]);
    expect(Object.entries(together([ring!, ring!])!.parts[0]!.by)).toEqual([['constructor', 14], ['toString', 4]]);
  });
  it('makes rings by the number and the zoom, always inside of a cell', () => {
    for (let zoom = 0; zoom < 17; zoom++) {
      const g = { zoom, among: amongAt(zoom) };
      const sizes = [2, 100, 10_000, 539_323, 40_000_000].map((n) => ringRadius(n, g));
      expect([...sizes].sort((a, b) => a - b)).toEqual(sizes);
      expect(2 * sizes.at(-1)!).toBeLessThan(zoom <= 5 ? 136 : 96);
    }
    expect(ringRadius(1000, { zoom: 3, among: 2 })).toBeGreaterThan(ringRadius(1000, { zoom: 15, among: 1 }));
  });
});

describe('parts of a ring', () => {
  const [food, shops, one] = catalog([
    { id: 'food', color: '#ea580c', categories: kinds(3) },
    { id: 'shops', color: '#db2777', categories: kinds(12) },
    { id: 'one', color: '#16a34a', categories: kinds(1) },
  ]) as [CatalogLayer, CatalogLayer, CatalogLayer];

  it('are layers when there are several, categories when there is one', () => {
    const parts: Part[] = [{ layer: 'shops', n: 5, by: { k0: 5 } }, { layer: 'food', n: 10, by: { k2: 3, k0: 6 } }];
    expect(slices(parts, [food, shops], 'dark')).toMatchObject([{ layer: 'food', color: '#ea580c', n: 10 }, { layer: 'shops', color: '#db2777', n: 5 }]);
    expect(slices(parts, [food], 'dark')).toEqual([
      { layer: 'food', category: 'k0', color: categoryColor(food, 'k0', 'dark'), n: 6 },
      { layer: 'food', category: 'k2', color: categoryColor(food, 'k2', 'dark'), n: 3 },
      { layer: null, category: null, color: '#a9b3c1', n: 1 },
    ]);
  });
  it('are the layer itself when an older server does not count categories', () => {
    expect(slices([{ layer: 'food', n: 9, by: {} }], [food], 'light')).toEqual([{ layer: 'food', category: null, color: '#ea580c', n: 9 }]);
    expect(categoryColor(one, 'k0', 'light'), 'one category is the layer').toBe('#16a34a');
  });
  it('have the colour of the layer where the source colours only some categories', () => {
    const [l] = catalog([{ id: 'q', color: '#112233', categories: [{ id: 'a', color: '#445566' }, { id: 'b' }, { id: 'c' }] }]) as [CatalogLayer];
    expect(['a', 'b', 'c', 'gone'].map((id) => categoryColor(l, id, 'dark'))).toEqual(['#445566', '#112233', '#112233', '#a9b3c1']);
    const ring = { at: [0, 0], n: 6, r: 16, bounds: [0, 0, 0, 0], parts: [{ layer: 'q', n: 6, by: { a: 1, b: 2, c: 3 } }] } satisfies Ring;
    expect(drawRings([ring], [], [l], { theme: 'dark', surface: '#000000', track: '#000000', text: '#ffffff', casing: '#ffffff' }, () => 1)!.rings!.parts, 'one arc for a colour').toEqual([[{ color: 0, count: 1 }, { color: 1, count: 5 }]]);
  });
  it('never have more colours than the map takes, and lose no object', () => {
    const [l] = catalog([{ id: 'q', color: '#112233', categories: Array.from({ length: 400 }, (_, i) => ({ id: `k${i}`, color: `#${(i + 1).toString(16).padStart(6, '0')}` })) }]) as [CatalogLayer];
    const rings = Array.from({ length: 200 }, (_, i): Ring => ({ at: [0, 0], n: 5, r: 16, bounds: [0, 0, 0, 0], parts: [{ layer: 'q', n: 5, by: { [`k${2 * i}`]: 2, [`k${2 * i + 1}`]: 3 } }] }));
    const { colors, parts } = drawRings(rings, [], [l], { theme: 'dark', surface: '#000000', track: '#000000', text: '#ffffff', casing: '#ffffff' }, () => 1)!.rings!;
    expect(colors).toHaveLength(255);
    expect(colors.at(-1)).toBe('#a9b3c1');
    for (const p of parts) expect([p.reduce((s, x) => s + x.count, 0), p.every((x) => x.color < 255)]).toEqual([5, true]);
  });
  it('are chosen by the layers the map shows, not by those that are on', () => {
    const all = [food, shops, one];
    const ids = (shown: string[]) => ringLayers(all, Object.fromEntries(shown.map((id) => [id, { total: 0, truncated: false, marks: [], shapes: [] }])), (l) => l.id !== 'one').map((l) => l.id);
    expect(ids(['food', 'one'])).toEqual(['food']);
    expect(ids(['food', 'shops'])).toEqual(['food', 'shops']);
  });
  it('do not change with the opacity of a layer that is alone', () => {
    expect(sharesOf([0.3])).toEqual({ most: 0.3, shares: [1] });
    expect(sharesOf([0.9]).shares).toEqual(sharesOf([0.3]).shares);
    expect(sharesOf([0.4, 0.8]).shares).toEqual([0.5, 1]);
    expect(sharesOf([0, 0]).shares).toEqual([1, 1]);
  });
  it('fold into six and the rest without losing an object', () => {
    const by = Object.fromEntries(kinds(12).map((k, i) => [k.id, i + 1]));
    const folded = fold(slices([{ layer: 'shops', n: 80, by }], [shops], 'light'), 'light');
    expect(folded.length).toBeLessThanOrEqual(7);
    expect(folded.reduce((s, x) => s + x.n, 0)).toBe(80);
    expect(folded.at(-1)).toMatchObject({ layer: null, category: null });
    expect(new Set(folded.map((x) => x.color)).size).toBe(folded.length);
  });
  it('are named in the colours of the ring: what is folded is grey in the card too', () => {
    for (const n of [7, 8, 12]) {
      const [l] = catalog([{ id: 'x', color: '#db2777', categories: kinds(n) }]) as [CatalogLayer];
      const by = Object.fromEntries(l.categories.map((k, i) => [k.id, (i * 5) % 12 + 1]));
      const all = slices([{ layer: 'x', n: Object.values(by).reduce((a, b) => a + b, 0) + 2, by }], [l], 'light');
      const sums = (list: readonly { color: string; n: number }[]) => list.reduce<Record<string, number>>((o, s) => ({ ...o, [s.color]: (o[s.color] ?? 0) + s.n }), {});
      expect(sums(asDrawn(all, 'light')), `${n} categories`).toEqual(sums(fold(all, 'light')));
      expect(fold(all, 'light').length).toBeLessThanOrEqual(7);
      expect(asDrawn(all, 'light').map((s) => s.category)).toEqual(all.map((s) => s.category));
    }
  });
  it('have hues for the most frequent categories of a long layer', () => {
    const ids = ['mall', 'supermarket', 'market', 'convenience', 'specialty_food', 'clothes', 'electronics', 'home', 'beauty', 'gifts', 'pawnbroker', 'other_shop', 'children', 'pickup'];
    const [l] = catalog([{ id: 'shops', color: '#db2777', categories: ids.map((id) => ({ id })) }]) as [CatalogLayer];
    const grey = categoryColor(l, 'gone', 'light');
    expect(ids.filter((id) => categoryColor(l, id, 'light') === grey)).toEqual(['mall', 'market', 'gifts', 'pawnbroker', 'children', 'pickup']);
    expect(new Set(ids.map((id) => categoryColor(l, id, 'light'))).size).toBe(9);
    // Almaty: by the order of the catalogue more than a half of the ring was grey.
    const by = { convenience: 769, other_shop: 619, specialty_food: 387, beauty: 365, clothes: 270, pickup: 251, supermarket: 211, electronics: 211, home: 200, mall: 100, market: 100, gifts: 100, pawnbroker: 50, children: 50 };
    const rest = fold(slices([{ layer: 'shops', n: 3683, by }], [l], 'light'), 'light').at(-1)!;
    expect([rest.layer, rest.n / 3683 < 0.33]).toEqual([null, true]);
  });
  it('are one overlay with the lone marks, which keep their looks', () => {
    const layers = { food: [mark(X + 10, Y + 10, 1, { category: 'k1' }), mark(X + 300, Y + 10, 9)], shops: [mark(X + 500, Y, 1, { color: '#ffee00', size: 40 })] };
    const { rings, lone } = gather(layers, grid);
    const singles = singlesOf(layers, lone);
    expect(singles.map((s) => [s.layer, s.mark])).toEqual([['food', layers.food[0]], ['shops', layers.shops[0]]]);
    const look = { theme: 'dark' as const, surface: '#131b29', track: '#2c3a4e', text: '#f4f7fc', casing: '#ffffff' };
    const o = drawRings(rings, singles, [food, shops], look, (l) => (l === 'food' ? 1 : 0.5))!;
    expect(o).toMatchObject({
      counts: [9, 1, 1], colors: ['#131b29', '#ea580c', '#ffee0080'], textColors: ['#f4f7fc', '#000000', '#00000080'], outline: { color: '#ffffff', width: 1.5 },
      rings: { colors: ['#ea580c', '#db277780'], parts: [[{ color: 0, count: 9 }], [{ color: 0, count: 1 }], [{ color: 1, count: 1 }]] },
    });
    expect(o.widths!.slice(1)).toEqual([24, 40]);
    // With one layer on the map a lone mark brings its category into the ring.
    expect(drawRings([], singles.slice(0, 1), [food], look, () => 1)!.rings).toMatchObject({ colors: [categoryColor(food, 'k1', 'dark')], parts: [[{ color: 0, count: 1 }]] });
    expect(together([rings[0]!, ...singles.map(asRing)])).toMatchObject({ n: 11, parts: [{ layer: 'food', n: 10, by: { k1: 1 } }, { layer: 'shops', n: 1 }] });
  });
  it('go to the map as numbers of colours, paler for a paler layer', () => {
    const ring = { at: [76, 43] as [number, number], n: 15, r: 20, bounds: [76, 43, 76, 43] as [number, number, number, number], parts: [{ layer: 'food', n: 10, by: {} }, { layer: 'shops', n: 5, by: {} }] };
    const look = { theme: 'dark' as const, surface: '#131b29', track: '#2c3a4e', text: '#f4f7fc', casing: '#ffffff' };
    expect(drawRings([ring, ring], [], [food, shops], look, (l) => (l === 'food' ? 1 : 0.5))).toMatchObject({
      counts: [15, 15], widths: [40, 40], rings: { colors: ['#ea580c', '#db277780'], parts: [[{ color: 0, count: 10 }, { color: 1, count: 5 }], [{ color: 0, count: 10 }, { color: 1, count: 5 }]], background: '#131b29d9' },
    });
    expect(drawRings([], [], [food], look, () => 1)).toBeNull();
    expect(drawRings([ring], [], [food], { ...look, surface: '#fff' }, () => 1)!.rings!.background, 'as a built stylesheet writes it').toBe('#ffffffd9');
  });
  it('keep the number readable over any map', () => {
    const channels = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
    const light = (c: number[]) => c.map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i]!, 0);
    for (const [surface, text] of [['#131b29', '#f4f7fc'], ['#ffffff', '#0b1220']] as const) {
      const glass = drawRings([{ at: [0, 0], n: 2, r: 16, bounds: [0, 0, 0, 0], parts: [] }], [], [], { theme: 'dark', surface, track: '#000000', text, casing: '#ffffff' }, () => 1)!.rings!.background;
      const a = parseInt(glass.slice(7), 16) / 255;
      for (const under of [0, 255]) {
        const [x, y] = [light(channels(glass).map((v) => v * a + under * (1 - a))), light(channels(text))].sort((p, q) => q - p) as [number, number];
        expect((x + 0.05) / (y + 0.05)).toBeGreaterThan(4.5);
      }
    }
  });
});

describe('the card', () => {
  const words = { title: 'Всего', other: 'Другое', number: String, more: (v: number) => `ещё ${v}`, name: (s: { category: string | null }) => s.category ?? '' };
  it('has the largest first, the nameless last, and says how many did not fit', () => {
    const all = [...Array.from({ length: 10 }, (_, i) => ({ layer: 'a', category: `k${i}`, color: '#000000', n: i + 1 })), { layer: null, category: null, color: '#111111', n: 945 }];
    const c = cardOf(1000, all, words);
    expect(c.rows.map((r) => r.name)).toEqual(['k9', 'k8', 'k7', 'k6', 'k5', 'k4', 'k3', 'k2']);
    expect(c.more).toBe('ещё 3');
    expect(cardOf(1000, all.slice(0, 1), words).rows[0]!.share).toBe('<\u00A01\u00A0%');
    expect(cardOf(1000, [{ ...all[0]!, n: 999 }], words).rows[0]!.share, 'almost all is not all').toBe('99\u00A0%');
  });
  it('adds up rings that the map drew as one', () => {
    const ring = (n: number, w: number) => ({ at: [w, 0] as [number, number], n, r: 16, bounds: [w, 0, w + 1, 1] as [number, number, number, number], parts: [{ layer: 'a', n, by: { k: n } }] });
    expect(together([ring(5, 1), ring(3, 4)])).toEqual({ at: [1, 0], n: 8, bounds: [1, 0, 5, 1], parts: [{ layer: 'a', n: 8, by: { k: 8 } }] });
    expect(together([])).toBeNull();
    // Over the 180th meridian the box goes the short way.
    expect(together([ring(5, 178), ring(3, -179)])!.bounds).toEqual([178, 0, 182, 1]);
    expect(together([ring(3, -179), ring(5, 178)])!.bounds).toEqual([178, 0, 182, 1]);
  });
  it('reads the categories of a group, and only numbers', () => {
    const { a } = readMarks({ layers: { a: { marks: [{ at: [1, 2], n: 5, by: { x: 3, y: 'z', w: 0 } }, { at: [1, 2] }] } } });
    expect(a!.marks.map((m) => m.by)).toEqual([{ x: 3 }, null]);
  });
});
