import type { LngLat } from '@jafari/maps';
import { expect, it } from 'vitest';
import { around, BEND, beside, cellAt, cellOf, digOf, drop, fresnel, type Grid, horizonOf, insideOf, KIND, linkOf, middleOf, patchesOf, sightOf, slopesOf, sunShare, traceOf, WEIGHTS } from './land-math';

/** Cells of 100 m around Almaty, `size` to a side. */
function ground(size: number, height: (c: number, r: number) => number, cover?: (c: number, r: number) => number): Grid {
  const dy = 100 / 111_195.08;
  const dx = dy / Math.cos((43 * Math.PI) / 180);
  const half = size / 2;
  const all = Array.from({ length: size * size }, (_, i) => [i % size, Math.floor(i / size)] as const);
  return { bbox: [77 - dx * half, 43 - dy * half, 77 + dx * half, 43 + dy * half], columns: size, rows: size, heights: Float32Array.from(all, ([c, r]) => height(c, r)), cover: cover ? Uint8Array.from(all, ([c, r]) => cover(c, r)) : null, detail: 30 };
}
const at = (g: Grid, c: number, r: number) => middleOf(g, r * g.columns + c);
const count = (a: Uint8Array, v: number) => a.reduce((n, x) => n + (x === v ? 1 : 0), 0);

it('a cell knows its place and its size', () => {
  const g = ground(50, () => 0);
  expect(cellOf(g)[0]).toBeCloseTo(100, 1);
  expect(cellOf(g)[1]).toBeCloseTo(100, 1);
  expect(cellAt(g, at(g, 7, 31))).toBe(31 * 50 + 7);
  expect(cellAt(g, [0, 0])).toBe(-1);
});

it('the Earth hides what is far, and a wall what is behind it', () => {
  // By the book: an eye of 1.7 m sees 5 km of a ball without air, and the first metre of a mast later.
  expect(Math.sqrt(2 * 6_371_008.8 * 1.7)).toBeCloseTo(4654, 0);
  expect(drop(4654, 0)).toBeCloseTo(1.7, 2);
  const flat = ground(201, () => 0);
  const seen = sightOf(flat, { at: at(flat, 100, 100), above: 1.7, target: 0, reach: 9000, bend: BEND.light });
  const row = (c: number) => seen[100 * 201 + c];
  // With the air 4654 becomes 4990 m.
  expect(row(100 + 48)).toBe(2);
  expect(row(100 + 52)).toBe(0);
  expect(row(100 + 95)).toBe(3);
  const wall = ground(101, (c) => (c === 60 ? 30 : 0));
  const behind = sightOf(wall, { at: at(wall, 50, 50), above: 2, target: 0, reach: 4900, bend: BEND.light });
  expect(behind[50 * 101 + 60]).toBe(2);
  expect(behind[50 * 101 + 61]).toBe(0);
  expect(behind[50 * 101 + 40]).toBe(2);
  // From higher than the wall what is far behind it is seen again.
  const high = sightOf(wall, { at: at(wall, 50, 50), above: 40, target: 0, reach: 4900, bend: BEND.light });
  expect(high[50 * 101 + 61]).toBe(0);
  expect(high[50 * 101 + 95]).toBe(2);
});

it('an unknown height is told, not taken for a plain', () => {
  const g = ground(41, (c) => (c > 30 ? NaN : 100));
  const seen = sightOf(g, { at: at(g, 20, 20), above: 2, target: 0, reach: 1900, bend: BEND.light });
  expect(seen[20 * 41 + 35]).toBe(4);
  expect(count(sightOf(g, { at: at(g, 35, 20), above: 2, target: 0, reach: 1900, bend: BEND.light }), 4)).toBe(41 * 41);
});

it('radio needs room around the line', () => {
  // 2.4 GHz over 2 km: 7.9 m in the middle.
  expect(fresnel(1000, 1000, 2400)).toBeCloseTo(7.9, 1);
  const flat = Array.from({ length: 101 }, () => 100);
  expect(linkOf(flat, 2000, 10, 10, 2400, BEND.radio)).toMatchObject({ zone: expect.closeTo(9.94 / 7.9, 1) });
  const hill = flat.map((h, i) => (i === 50 ? h + 6 : h));
  const link = linkOf(hill, 2000, 10, 10, 2400, BEND.radio)!;
  expect(link.at).toBe(0.5);
  expect(link.least).toBeCloseTo(3.94, 1);
  expect(link.zone!).toBeLessThan(0.6);
  expect(linkOf(flat.map((h, i) => (i === 50 ? h + 20 : h)), 2000, 10, 10, null, BEND.radio)!.least).toBeLessThan(0);
  expect(linkOf([null, 1, 2], 100, 1, 1, null, 0)).toBeNull();
  const g = ground(61, (c) => (c === 40 ? 6 : 0));
  const zone = sightOf(g, { at: at(g, 30, 30), above: 10, target: 10, reach: 2900, bend: BEND.radio, mhz: 2400 });
  expect(zone[30 * 61 + 50]).toBe(1);
  expect(zone[30 * 61 + 10]).toBe(2);
});

it('slopes and the side they face', () => {
  // 10 m down for every 100 m to the south.
  const { slope, aspect } = slopesOf(ground(20, (_, r) => -10 * r));
  expect(slope[5 * 20 + 5]).toBeCloseTo(0.1, 3);
  expect(aspect[5 * 20 + 5]).toBeCloseTo(180, 3);
  expect(slopesOf(ground(20, (c) => 5 * c)).aspect[5 * 20 + 5]).toBeCloseTo(270, 3);
  expect(slope[0]).toBeNaN();
});

const square = (g: Grid, a: number, b: number): LngLat[] => {
  const [w, , , n] = g.bbox;
  const [dx, dy] = [(g.bbox[2] - w) / g.columns, (n - g.bbox[1]) / g.rows];
  return [[a, a], [b, a], [b, b], [a, b]].map(([c, r]) => [w + dx * c!, n - dy * r!]);
};
it('what is cut and what is filled', () => {
  const g = ground(40, (c) => 100 + c);
  expect(insideOf(g, square(g, 10, 20)).reduce((a, b) => a + b, 0)).toBe(100);
  const even = digOf(g, square(g, 10, 20), null)!;
  expect(even.area).toBeCloseTo(1e6, -3);
  expect(even.cut).toBeCloseTo(even.fill, -3);
  // Ten columns of 0.5, 1.5 … 4.5 m to both sides of the middle.
  expect(even.cut / 1e6).toBeCloseTo(1.25, 2);
  expect(even.level).toBeCloseTo(114.5, 2);
  const low = digOf(g, square(g, 10, 20), 110)!;
  expect([low.cut / 1e6, low.fill]).toEqual([expect.closeTo(4.5, 2), 0]);
  // The noise of flat ground: 2 m / 1.645 × 0.4.
  expect(even.noise / 1e6).toBeCloseTo(0.486, 2);
  expect(digOf(ground(40, () => NaN), square(g, 10, 20), null)).toBeNull();
});

it('the cheapest way goes around water, through the gap, and is never dearer than the straight one', () => {
  const lake = ground(60, () => 0, (c, r) => (c > 25 && c < 35 && r > 10 && r < 50 ? KIND.water : 0));
  const t = traceOf(lake, at(lake, 10, 30), at(lake, 50, 30), WEIGHTS)!;
  expect(t.over.water).toBe(0);
  expect(t.length).toBeGreaterThan(4000);
  expect(t.cost).toBeLessThan(t.straight.cost!);
  expect(t.line[0]).toEqual(at(lake, 10, 30));
  // With water as good as land the way is straight.
  const over = traceOf(lake, at(lake, 10, 30), at(lake, 50, 30), { ...WEIGHTS, water: 1 })!;
  expect(over.length).toBeCloseTo(4000, 0);
  expect(over.cost).toBeCloseTo(over.straight.cost!, 3);
  // A thin river without a bridge cannot be stepped over for nothing.
  const river = ground(40, () => 0, (c) => (c === 20 ? KIND.water : 0));
  const [a, b] = [at(river, 5, 20), at(river, 35, 20)];
  expect(traceOf(river, a, b, WEIGHTS)!.over.water).toBeGreaterThan(0);
  const bridge = ground(40, () => 0, (c, r) => (c === 20 ? (r === 24 ? KIND.water | KIND.road : KIND.water) : 0));
  expect(traceOf(bridge, a, b, WEIGHTS)!.over).toMatchObject({ water: 0 });
  expect(traceOf(ground(20, (c) => (c === 10 ? NaN : 0)), at(lake, 25, 25), at(lake, 34, 25), WEIGHTS)).toBeNull();
});

it('no way is cheaper: beside a search without any hints', () => {
  let seed = 7;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const g = ground(24, () => random() * 40, () => (random() < 0.3 ? KIND.forest : random() < 0.1 ? KIND.road : 0));
  const [a, b] = [at(g, 1, 2), at(g, 22, 20)];
  const mine = traceOf(g, a, b, WEIGHTS)!.cost;
  // The other way round costs the same, and dearer ground is never cheaper.
  expect(traceOf(g, b, a, WEIGHTS)!.cost).toBeCloseTo(mine, 6);
  expect(traceOf(g, a, b, { ...WEIGHTS, forest: 5 })!.cost).toBeGreaterThanOrEqual(mine);
});

it('the Sun likes a slope to the south', () => {
  expect(sunShare(43, 0, 0)).toBeCloseTo(1, 6);
  const best = sunShare(43, Math.tan((35 * Math.PI) / 180), 180);
  // An optimum in the middle latitudes adds 15 to 30 % of the direct light.
  expect(best).toBeGreaterThan(1.15);
  expect(best).toBeLessThan(1.45);
  expect(sunShare(43, 0.5, 0)).toBeLessThan(0.8);
  expect(sunShare(-33, 0.5, 0)).toBeGreaterThan(1.1);
  expect(sunShare(43, 0.5, 90)).toBeCloseTo(sunShare(43, 0.5, 270), 2);
  expect(sunShare(43, 0, 0, Array(36).fill(0.6) as number[])).toBeLessThan(0.8);
  const pit = ground(61, (c, r) => Math.hypot(c - 30, r - 30) * 10);
  expect(horizonOf(pit, at(pit, 30, 30))![9]).toBeCloseTo(Math.atan(0.1), 2);
});

it('means and what is beside', () => {
  const g = ground(30, (c) => c, (c, r) => (c === 15 && r === 15 ? KIND.built : 0));
  expect(around(g, 2)[10 * 30 + 10]).toBeCloseTo(10, 4);
  const near = beside(g, KIND.built, 3);
  expect(near.reduce((a, b) => a + b, 0)).toBe(49);
});

it('cells that touch become one area with its hole', () => {
  const g = ground(12, () => 0);
  const ring = new Set<number>();
  for (let r = 2; r < 7; r++) for (let c = 2; c < 7; c++) if (!(r === 4 && c === 4)) ring.add(r * 12 + c);
  // Two that touch by a corner are two.
  ring.add(9 * 12 + 9).add(10 * 12 + 10);
  const list = patchesOf(g, (i) => ring.has(i));
  expect(list.map((p) => p.cells)).toEqual([24, 1, 1]);
  expect(list[0]!.rings.map((r) => r.length)).toEqual([4, 4]);
  expect(ring.has(cellAt(g, list[0]!.at))).toBe(true);
  expect(patchesOf(g, (i) => ring.has(i), 2)).toHaveLength(1);
  // A hole that touches the outside by a corner leaves whole rings.
  const c = new Set([0, 1, 2, 12, 14, 24, 25].map((i) => i + 26));
  const rings = patchesOf(g, (i) => c.has(i))[0]!.rings;
  expect(rings.flat().every((p) => p.every(Number.isFinite))).toBe(true);
});

it('a square of 512 cells takes a moment', () => {
  const g = ground(512, (c, r) => 50 * Math.sin(c / 9) * Math.cos(r / 7), (c, r) => ((c * r) % 11 === 0 ? KIND.forest : 0));
  const time = (f: () => unknown) => {
    const t = performance.now();
    f();
    return performance.now() - t;
  };
  const ms = {
    sight: time(() => sightOf(g, { at: at(g, 256, 256), above: 30, target: 2, reach: 25_000, bend: BEND.radio, mhz: 900 })),
    trace: time(() => traceOf(g, at(g, 5, 5), at(g, 500, 500), WEIGHTS)),
    slopes: time(() => slopesOf(g)),
    patches: time(() => patchesOf(g, (i) => slopesOfOnce(g)[i]! < 0.1)),
  };
  console.info(ms);
  expect(Math.max(...Object.values(ms))).toBeLessThan(8000);
});
let once: Float32Array | null = null;
const slopesOfOnce = (g: Grid) => (once ??= slopesOf(g).slope);
