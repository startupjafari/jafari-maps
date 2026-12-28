import type { LngLat } from '@jafari/maps';
import { describe, expect, it } from 'vitest';
import { lineLength } from '../../lib/geo';
import { isFine, lineHeights, samples } from './heights';

const slope = (n: number, by: number, from = 700) => Array.from({ length: n }, (_, i) => from + by * i);

describe('heights along a line', () => {
  it('asks every 30 m, and no more than four requests on a long line', () => {
    const line: LngLat[] = [[76.9, 43.2], [76.9, 43.21]];
    const length = lineLength(line);
    const near = samples(line, length);
    expect(near.points.length).toBe(Math.ceil(length / 30) + 1);
    expect(isFine(near.step)).toBe(true);
    expect([near.points[0], near.points.at(-1)]).toEqual(line);
    const far = samples([[50, 45], [80, 50]], 2_300_000);
    expect(far.points.length).toBe(2048);
    expect(far.step * 2047).toBeCloseTo(2_300_000, 3);
    expect(isFine(far.step)).toBe(false);
    expect(samples([[1, 1], [1, 1.00001]], 1).points.length).toBe(2);
  });
  it('keeps a steady slope as it is', () => {
    const r = lineHeights(slope(101, 3), 30)!;
    expect(r.profile).toMatchObject({ ascent: 300, descent: 0, min: 700, max: 1000 });
    expect(r.steepest!.slope).toBeCloseTo(0.1, 6);
    expect(r.steepest!.over).toBe(210);
    expect(r.profile.height[0]).toBe(700);
    expect(r.profile.height.at(-1)).toBe(1000);
  });
  it('does not add up the noise of the model', () => {
    const r = lineHeights(Array.from({ length: 200 }, (_, i) => 800 + (i % 2 ? 3 : -3)), 30)!;
    expect(r.profile).toMatchObject({ ascent: 0, descent: 0 });
    expect(r.steepest!.slope).toBeLessThan(0.02);
  });
  it('counts a hill both ways, and the way down is steep as well', () => {
    const r = lineHeights([...slope(50, 3), ...slope(26, -6, 847)], 30)!;
    expect(r.profile.ascent).toBeGreaterThan(130);
    expect(r.profile.descent).toBeGreaterThan(130);
    expect(r.steepest!.slope).toBeCloseTo(0.2, 2);
  });
  it('leaves a gap where the height is unknown and does not jump over it', () => {
    const r = lineHeights([...slope(20, 0, 500), ...Array(20).fill(null), ...slope(20, 0, 900)], 30)!;
    expect(r.profile.height.slice(20, 40)).toEqual(Array(20).fill(null));
    expect(r.steepest!.slope).toBe(0);
    expect(r.profile).toMatchObject({ min: 500, max: 900 });
  });
  it('has nothing to say without heights, and no slope for a stretch too short', () => {
    expect(lineHeights([null, null, null], 30)).toBeNull();
    const r = lineHeights([700, 702, 704], 25)!;
    expect(r.steepest).toBeNull();
    expect(r.profile.height).toEqual([700, 702, 704]);
    // Height zero is a height.
    expect(lineHeights([null, 0, -28], 30)!.profile).toMatchObject({ min: -28, max: 0, height: [null, 0, -28] });
  });
  it('draws at most 202 points, and the top is among them', () => {
    const all = slope(2000, 0, 300);
    for (let i = 1001; i < 1012; i++) all[i] = 420;
    const { profile } = lineHeights(all, 30)!;
    expect(profile.height.length).toBeLessThanOrEqual(202);
    expect(Math.round(Math.max(...(profile.height as number[])))).toBe(profile.max);
  });
});
