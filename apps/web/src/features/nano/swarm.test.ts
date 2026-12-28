import { describe, expect, it } from 'vitest';
import { arcAt, covered, netAt, roundAt, type V3 } from './swarm';

const long = (p: V3) => Math.hypot(...p);

describe('the lights round the planet', () => {
  it('stay at their distance, and half of the way is behind', () => {
    let behind = 0;
    for (let i = 0; i < 360; i++) {
      const p = roundAt((i / 180) * Math.PI, 1.4, 1.2, 0.5);
      expect(long(p)).toBeCloseTo(1.4, 6);
      if (p[2] < 0) behind++;
    }
    expect(Math.abs(behind - 180)).toBeLessThan(3);
  });
  it('are hidden only behind the disc', () => {
    expect(covered([0.2, 0.1, -1.3])).toBe(true);
    expect(covered([0.2, 0.1, 1.3])).toBe(false);
    expect(covered([1.2, 0, -0.4])).toBe(false);
  });
});

describe('the net and the arcs', () => {
  it('the net lies on the surface', () => {
    for (const [lon, lat] of [[0, 0], [2, 1], [-1, -1.4]] as const) expect(long(netAt(lon, lat))).toBeCloseTo(1, 6);
  });
  it('an arc begins and ends on the surface and is above it between', () => {
    const [a, b] = [netAt(0.2, 0.3), netAt(1.6, -0.5)];
    for (const [t, end] of [[0, a], [1, b]] as const) arcAt(a, b, t).forEach((v, i) => expect(v).toBeCloseTo(end[i]!, 6));
    expect(long(arcAt(a, b, 0.5))).toBeGreaterThan(1.2);
    expect(arcAt(a, a, 0.5).every(Number.isFinite)).toBe(true);
  });
});
