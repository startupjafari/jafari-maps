import type { LngLat } from '@jafari/maps';
import { describe, expect, test } from 'vitest';
import { type Fix, type Progress, Tracker } from './track';

/* The cases and numbers of crates/routing/tests/track.rs. */

const Y = 6_371_008.8 * (Math.PI / 180);
const at = (x: number, y: number): LngLat => [76.9 + x / (Y * Math.cos((43.2 * Math.PI) / 180)), 43.2 + y / Y];
const fix = (x: number, y: number, bearing: number | null): Fix => ({ position: at(x, y), bearing, speed: 10, accuracy: 5 });

/** Metres of the line with 10 m/s; `legs` are the points of the line where steps begin. */
function route(points: [number, number][], legs: number[][]) {
  const gap = (a: number, b: number) => points.slice(a, b).reduce((s, p, i) => s + Math.hypot(points[a + i + 1]![0] - p[0], points[a + i + 1]![1] - p[1]), 0);
  return {
    geometry: points.map(([x, y]) => at(x, y)),
    legs: legs.map((l) => ({ steps: l.map((g, i) => ({ geometry_index: g, duration: gap(g, l[i + 1] ?? g) / 10 })) })),
  };
}
/** East, north, back west above and south across the first street: the route crosses itself at (500, 0). */
const knot = route(
  [[0, 0], [500, 0], [1000, 0], [1000, 250], [1000, 500], [500, 500], [500, 250], [500, 0], [500, -500]],
  [[0, 2, 3], [3, 4, 5, 6], [6, 8]],
);
const LENGTH = 3000;
const t = Tracker.of(knot)!;
const near = (a: number, b: number, d: number) => expect(Math.abs(a - b), `${a} is not ${b}`).toBeLessThan(d);

describe('following a route', () => {
  test('a whole trip', () => {
    near(t.length, LENGTH, 8);
    const corners = [[0, 0], [1000, 0], [1000, 500], [500, 500], [500, -500]] as const;
    let last: Progress | null = null;
    let done = 0;
    for (let k = 0; k + 1 < corners.length; k++) {
      const [a, b] = [corners[k]!, corners[k + 1]!];
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
      const len = Math.hypot(dx, dy);
      const bearing = ((Math.atan2(dx, dy) * 180) / Math.PI + 360) % 360;
      for (let s = 0; s < len; s += 20) {
        // Eight metres aside, as receivers do.
        const p: Progress = t.follow(fix(a[0] + (dx / len) * s + 6, a[1] + (dy / len) * s + 5, bearing), last);
        expect(['on_route', 'arrived'], `${k} ${s}`).toContain(p.status);
        near(p.distanceLeft, LENGTH - done - s, 12);
        if (last) expect(p.durationLeft).toBeLessThanOrEqual(last.durationLeft + 1);
        last = p;
      }
      done += len;
    }
    const end = t.follow(fix(500, -495, 180), last);
    expect(end.status).toBe('arrived');
    expect(end.durationLeft).toBeLessThan(2);
    expect(end.leg).toBe(2);
  });

  test('the crossing is told by direction', () => {
    near(t.follow(fix(500, 0, 90), null).distanceLeft, 2500, 10);
    near(t.follow(fix(500, 0, 180), null).distanceLeft, 500, 10);
    // Without a direction the previous place decides.
    const p = t.follow(fix(500, 100, 180), null);
    near(t.follow(fix(500, 0, null), p).distanceLeft, 500, 10);
  });

  test('leaving the route is noticed and noise is not', () => {
    const start = t.follow(fix(200, 0, 90), null);
    expect([start.status, start.doubts]).toEqual(['on_route', 0]);
    // One stray reading.
    const stray = t.follow(fix(220, 60, 90), start);
    expect(stray.status).toBe('doubtful');
    const back = t.follow(fix(240, 3, 90), stray);
    expect([back.status, back.doubts]).toEqual(['on_route', 0]);
    // A turn into another street.
    let last = back;
    expect([40, 55, 70].map((y) => (last = t.follow(fix(245, -y, 180), last)).status)).toEqual(['doubtful', 'doubtful', 'off_route']);
    // Far away there is nothing to wait for.
    expect(t.follow(fix(200, -300, 180), back).status).toBe('off_route');
    // A poor receiver gets more room.
    expect(t.follow({ ...fix(220, 60, 90), accuracy: 80 }, start).status).toBe('on_route');
  });

  test('driving against the route is leaving it', () => {
    let last = t.follow(fix(300, 0, 90), null);
    for (const x of [290, 270, 250]) last = t.follow(fix(x, 0, 270), last);
    expect(last.status).toBe('off_route');
    // Standing still the bearing means nothing.
    expect(t.follow({ ...fix(300, 0, 270), speed: 0.3 }, null).status).toBe('on_route');
  });

  test('a new route continues in the direction of movement', () => {
    const here = fix(300, 0, 270);
    expect(t.follow(here, null).status).not.toBe('on_route');
    // What the server answers to `depart_bearing`: on to the end of the street, then back.
    const again = Tracker.of(route([[300, 0], [0, 0], [500, 0], [500, -500]], [[0, 1, 2, 3]]))!;
    expect(again.follow(here, null).status).toBe('on_route');
  });

  test('the step ahead', () => {
    const p = t.follow(fix(900, 0, 90), null);
    expect([p.leg, p.step, p.geometryIndex]).toEqual([0, 0, 1]);
    near(p.stepLeft, 100, 1);
    near(p.durationLeft, 210, 1);
  });

  test('strange input is survived', () => {
    const good = t.follow(fix(200, 0, 90), null);
    for (const v of [NaN, Infinity, 1e300, -500]) {
      const f: Fix = { position: [v, v], bearing: v, speed: v, accuracy: v };
      const p = t.follow(f, null);
      // Not a reason to look for another route.
      expect(p.status, String(v)).toBe('doubtful');
      expect(Number.isFinite(p.distanceLeft) && Number.isFinite(p.durationLeft)).toBe(true);
      expect(t.follow(f, good)).toEqual(good);
    }
    expect(Tracker.of({ ...knot, geometry: knot.geometry.slice(0, 1) })).toBeNull();
  });
});
