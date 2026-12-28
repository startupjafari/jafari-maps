import type { LngLat } from '@jafari/maps';
import { describe, expect, it } from 'vitest';
import { centreFor, densify, distance, formatCoords, halves, inBounds, parseCoords, ringArea, scaleBar, seen, selfIntersects, zoomFor } from './geo';

describe('geodesy', () => {
  it('matches the published Vincenty example, like geocore', () => {
    // Flinders Peak to Buninyong, Geoscience Australia.
    const d = distance([144.424867889, -37.951033417], [143.926495528, -37.652821139]);
    expect(Math.abs(d - 54972.271)).toBeLessThan(0.03);
  });
  it('survives antipodes and equal points', () => {
    expect(distance([0, 0], [180, 0])).toBeGreaterThan(2e7);
    expect(distance([76.9, 43.2], [76.9, 43.2])).toBe(0);
  });
  it('an octant is an eighth of the Earth, in either direction', () => {
    const ring: LngLat[] = [[0, 0], [90, 0], [90, 90], [0, 90]];
    const eighth = 510_065_621_724_089 / 8;
    expect(ringArea(ring) / eighth).toBeCloseTo(1, 6);
    expect(ringArea([...ring].reverse()) / eighth).toBeCloseTo(1, 6);
    expect(ringArea(ring.slice(0, 2))).toBe(0);
  });
  it('measures across the antimeridian the short way', () => {
    const a = ringArea([[179, 0], [-179, 0], [-179, 1], [179, 1]]);
    expect(a / ringArea([[0, 0], [2, 0], [2, 1], [0, 1]])).toBeCloseTo(1, 6);
  });
  it('knows a bow tie from a square', () => {
    expect(selfIntersects([[0, 0], [1, 1], [1, 0], [0, 1]])).toBe(true);
    expect(selfIntersects([[0, 0], [1, 0], [1, 1], [0, 1]])).toBe(false);
  });
  it('keeps the ends of a densified line and adds points between', () => {
    const l = densify([[50, 45], [80, 45]]);
    expect(l[0]).toEqual([50, 45]);
    expect(l.at(-1)).toEqual([80, 45]);
    // The great circle bows towards the pole.
    expect(Math.max(...l.map((p) => p[1]))).toBeGreaterThan(45.5);
    expect(densify([[76.9, 43.2], [76.91, 43.2]])).toHaveLength(2);
  });
});

describe('the zoom that shows a box', () => {
  // Four times as wide as it is high, on the equator.
  const box = [-20, -5, 20, 5] as [number, number, number, number];
  it('is that of the map when it is turned', () => {
    const flat = zoomFor(box, 800, 200);
    expect(zoomFor(box, 800, 200, 180)).toBeCloseTo(flat, 9);
    // On its side the long edge has to go into the short one.
    expect(flat - zoomFor(box, 800, 200, 90)).toBeCloseTo(2, 1);
    expect(zoomFor(box, 200, 800, 90)).toBeCloseTo(flat, 1);
    expect(zoomFor(box, 800, 200, 45)).toBeLessThan(flat);
  });
});

describe('scale bar', () => {
  it('is the longest 1-2-5 length that fits', () => {
    for (const z of [2, 5.3, 9, 14.7, 20]) {
      const s = scaleBar(43, z, 96);
      expect(s.px).toBeLessThanOrEqual(96);
      expect(s.px).toBeGreaterThan(96 / 2.6);
      expect([1, 2, 5]).toContain(Number(s.metres.toExponential(0)[0]));
    }
  });
});

describe('coordinates typed into the search field', () => {
  it.each([
    ['43.238, 76.889', [76.889, 43.238]],
    ['43,238 76,889', [76.889, 43.238]],
    ['43.238N 76.889E', [76.889, 43.238]],
    ['-33.8; 151.2', [151.2, -33.8]],
    ['33.8 S, 70.6 W', [-70.6, -33.8]],
  ])('%s', (text, p) => expect(parseCoords(text)).toEqual(p));
  it.each(['Абая 10, 12', '10, 12', '95.5, 76.1', '43.2', '', 'кафе'])('leaves "%s" to the search', (text) => expect(parseCoords(text)).toBeNull());
  it('round-trips with what we show', () => expect(parseCoords(formatCoords([76.88971, 43.23889]))).toEqual([76.88971, 43.23889]));
});

describe('centreFor', () => {
  it('is the point itself without a shift', () => {
    const [x, y] = centreFor([76.9, 43.2], 14, 30, [0, 0]);
    expect(x).toBeCloseTo(76.9, 9);
    expect(y).toBeCloseTo(43.2, 9);
  });
  it('moves the centre against the shift', () => {
    // 256 px of a world of 512: half a turn.
    expect(centreFor([90, 0], 0, 0, [128, 0])[0]).toBeCloseTo(0, 9);
    expect(centreFor([0, 0], 2, 0, [0, 100])[1]).toBeGreaterThan(0);
  });
});

describe('the 180th meridian', () => {
  it('is inside of what is seen, not its two ends', () => {
    const view = seen([[178, -19], [-178, -19], [-178, -15], [178, -15]], [179.5, -17]);
    expect(view).toEqual([178, -19, 182, -15]);
    expect(seen([[178, 1], [-178, 2]], [-179.5, 1])).toEqual([178, 1, 182, 2]);
    expect(seen([[70, 40], [80, 50]], [75, 45])).toEqual([70, 40, 80, 50]);
    expect([[179, -17], [-179, -17], [0, -17], [-177, -17]].map((p) => inBounds(p as LngLat, view))).toEqual([true, true, false, false]);
  });
  it('cuts a box for the server', () => {
    expect(halves([178, -19, 182, -15])).toEqual([[178, -19, 180, -15], [-180, -19, -178, -15]]);
    expect(halves([-182, 0, -178, 1])).toEqual([[178, 0, 180, 1], [-180, 0, -178, 1]]);
    expect(halves([70, 40, 80, 50])).toEqual([[70, 40, 80, 50]]);
    expect(halves([-180, -85, 180, 85])).toEqual([[-180, -85, 180, 85]]);
    expect(halves([-300, -85, 200, 85])).toEqual([[-180, -85, 180, 85]]);
  });
});
