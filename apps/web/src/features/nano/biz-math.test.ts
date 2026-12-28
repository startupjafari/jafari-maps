import type { LngLat } from '@jafari/maps';
import { describe, expect, it } from 'vitest';
import { apart, type Cells, closing, depot, gapsOf, middle, reached, split, type Zone } from './biz-math';

/** 40 × 40 cells about 220 m apart with ten people in each. */
const cells: Cells = { at: Array.from({ length: 1600 }, (_, i): LngLat => [76.8 + (i % 40) * 0.0027, 43.2 + Math.floor(i / 40) * 0.002]), people: Array(1600).fill(10) };
const circle = (x: number, y: number, km = 1): Zone => ({ at: [76.8 + x * 0.0027, 43.2 + y * 0.002], km });

describe('zones', () => {
  it('people are counted once, and who has two is known', () => {
    const r = reached(cells, [circle(10, 10), circle(13, 10), circle(30, 30)]);
    expect(r.all).toBe(16_000);
    const by = r.times.reduce((s, n) => s + n, 0) * 10;
    expect(r.each.reduce((s, e) => s + e.people, 0)).toBe(by);
    expect(r.covered + r.twice).toBe(by);
    expect(r.pairs).toEqual([{ a: 0, b: 1, people: r.twice }]);
    expect(r.each[2]).toEqual({ people: r.each[2]!.people, alone: r.each[2]!.people });
    expect(r.each[0]!.people).toBe(cells.at.filter((p) => apart(p, circle(10, 10).at) <= 1).length * 10);
  });
  it('an outline with a hole reaches as it is drawn', () => {
    const box = (a: number, b: number): LngLat[] => [[76.8 + a, 43.2 + a], [76.8 + b, 43.2 + a], [76.8 + b, 43.2 + b], [76.8 + a, 43.2 + b], [76.8 + a, 43.2 + a]];
    const shape = [[box(0.01, 0.05), box(0.02, 0.03)]];
    const r = reached(cells, [{ at: [76.8, 43.2], shape }]);
    const want = cells.at.filter(([x, y]) => [x - 76.8, y - 43.2].every((v) => v > 0.01 && v < 0.05) && ![x - 76.8, y - 43.2].every((v) => v > 0.02 && v < 0.03)).length;
    expect(r.covered).toBe(want * 10);
  });
  it('the best new place is where nobody reaches', () => {
    const r = reached(cells, [circle(10, 20, 2.5)]);
    const g = gapsOf(cells, r.times, 1, 3);
    expect(g).toHaveLength(3);
    expect(g[0]!.people).toBeGreaterThanOrEqual(g[1]!.people);
    for (const x of g) expect(apart(x.at, circle(10, 20).at)).toBeGreaterThan(2.5);
    // Those of the first one are not counted again.
    const all = cells.at.filter((p, i) => !r.times[i] && g.some((x) => apart(p, x.at) <= 1)).length * 10;
    expect(g.reduce((s, x) => s + x.people, 0)).toBe(all);
  });
});

it('a closing leaves those whom no other branch reaches', () => {
  const zones = [circle(10, 10), circle(13, 10), circle(30, 30)];
  const c = closing(cells, zones, 0);
  const r = reached(cells, zones);
  expect(c).toMatchObject({ people: r.each[0]!.people, left: r.each[0]!.alone });
  expect(c.kept + c.left).toBe(c.people);
  expect(c.next).toBeGreaterThan(1);
  expect(c.to[0]!.zone).toBe(1);
  expect(closing(cells, [circle(10, 10)], 0)).toMatchObject({ kept: 0, next: null, to: [] });
});

describe('territories', () => {
  const items = cells.at.map((at, i) => ({ at, weight: 1 + (i % 7) }));
  const box = [76.79, 43.19, 76.92, 43.29] as const;
  it.each([2, 3, 5, 8])('%i equal parts of one piece each', (n) => {
    const parts = split(items, n, box);
    expect(parts).toHaveLength(n);
    const all = items.reduce((s, x) => s + x.weight, 0);
    for (const p of parts) expect(Math.abs(p.weight / (all / n) - 1)).toBeLessThan(0.03);
    expect(parts.flatMap((p) => p.items).sort((a, b) => a - b)).toEqual(items.map((_, i) => i));
    const area = (r: LngLat[]) => Math.abs(r.reduce((s, p, i) => s + p[0] * r[(i + 1) % r.length]![1] - r[(i + 1) % r.length]![0] * p[1], 0)) / 2;
    expect(parts.reduce((s, p) => s + area(p.ring), 0)).toBeCloseTo(0.013, 6);
  });
  it('fewer places than managers are not cut', () => expect(split([{ at: [76.8, 43.2], weight: 1 }], 3, box)).toHaveLength(1));
});

it('a warehouse', () => {
  const at = middle([[76.8, 43.2], [76.9, 43.2], [76.85, 43.3], [76.85, 43.2]]);
  expect(at[0]).toBeCloseTo(76.85, 3);
  expect(at[1]).toBeLessThan(43.21);
  expect(depot([[0, 5, 9], [4, 0, 1], [null, 2, 0]], [0, 1, 2])).toEqual([{ at: 1, sum: 12, lost: 0 }, { at: 2, sum: 3, lost: 1 }, { at: 0, sum: 9, lost: 1 }]);
});
