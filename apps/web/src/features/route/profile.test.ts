import type { LngLat } from '@jafari/maps';
import { describe, expect, it } from 'vitest';
import { finder, heightRange, nearest, runs, ticks, walker } from './profile';

describe('elevation profile', () => {
  it('marks round values only, inside the range', () => {
    expect(ticks(0, 3400, 4)).toEqual([0, 1000, 2000, 3000]);
    expect(ticks(764, 1146, 4)).toEqual([800, 900, 1000, 1100]);
    expect(ticks(-32, 18, 4)).toEqual([-20, 0]);
    expect(ticks(5, 5, 4)).toEqual([5]);
  });
  it('does not turn a flat street into mountains', () => {
    const [a, b] = heightRange({ min: 780, max: 784 });
    expect(b - a).toBe(50);
    expect((a + b) / 2).toBe(782);
    const [c, d] = heightRange({ min: 700, max: 1700 });
    expect([c, d]).toEqual([620, 1780]);
  });
  it('breaks the line where heights are unknown', () => {
    expect(runs({ distance: [0, 1, 2, 3, 4], height: [null, 5, 6, null, 0] })).toEqual([[[1, 5], [2, 6]], [[4, 0]]]);
    expect(runs({ distance: [0, 1], height: [null, null] })).toEqual([]);
  });
  it('snaps to the closest sample', () => {
    const d = [0, 10, 30, 31];
    expect([-5, 4, 6, 19, 21, 30.4, 99].map((x) => nearest(d, x))).toEqual([0, 0, 1, 1, 2, 2, 3]);
  });
  it('walks along the line by length, not by the number of points', () => {
    const line: LngLat[] = [[76, 43], [76, 43.01], [76, 43.04]];
    const at = walker(line);
    expect(at(0)).toEqual([76, 43]);
    expect(at(0.5)[1]).toBeCloseTo(43.02, 6);
    expect(at(7)).toEqual([76, 43.04]);
    // A stop on the spot has no length.
    expect(walker([[1, 1], [1, 1]])(0.5)).toEqual([1, 1]);
  });
  it('goes over the 180th meridian the short way', () => {
    const at = walker([[179, 0], [-179, 0]]);
    expect(at(0.25)[0]).toBeCloseTo(179.5, 6);
    expect(at(0.75)[0]).toBeCloseTo(-179.5, 6);
    const { share, position } = finder([[179, 0], [-179, 0]])([-179.5, 0.1]);
    expect(share).toBeCloseTo(0.75, 6);
    expect(position[0]).toBeCloseTo(-179.5, 6);
  });
  it('finds the closest place of the line and how far along it is', () => {
    const line: LngLat[] = [[76, 43], [76, 43.01], [76, 43.04]];
    const find = finder(line);
    for (const share of [0, 0.1, 0.25, 0.6, 1]) expect(find(walker(line)(share)).share).toBeCloseTo(share, 6);
    // Aside, and past an end.
    expect(find([76.005, 43.02]).share).toBeCloseTo(0.5, 6);
    expect(find([76, 44])).toEqual({ share: 1, position: [76, 43.04] });
    expect(finder([[1, 1], [1, 1]])([1, 1]).share).toBe(0);
  });
});
