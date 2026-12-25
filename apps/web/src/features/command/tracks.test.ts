import { describe, expect, it } from 'vitest';
import { advance, type Fix, isDeviceId, PAUSE, placeAt, type Playing, readDevices, readTrack, stepFor } from './tracks';

const at = (s: number, x: number): Fix => ({ at: s * 1000, position: [x, 40], speed: null, heading: null });
/** Ten seconds of movement, a silence of 990 seconds, ten seconds more. */
const parts = [[at(0, 0), at(10, 1)], [at(1000, 5), at(1010, 6)]];

describe('the place of a device', () => {
  it('is between two points of one segment', () => {
    expect(placeAt(parts, 5000)).toMatchObject({ position: [0.5, 40], silent: null });
    expect(placeAt(parts, 10_000)).toMatchObject({ position: [1, 40], silent: null });
  });
  it('is never made up between segments: the mark stands and says so', () => {
    for (const t of [10_001, 500_000, 999_999]) expect(placeAt(parts, t)).toMatchObject({ position: [1, 40], silent: { since: 10_000, until: 1_000_000 } });
    expect(placeAt(parts, 1_000_000)).toMatchObject({ position: [5, 40], silent: null });
  });
  it('stays at the ends of the track', () => {
    expect(placeAt(parts, -5)?.position).toEqual([0, 40]);
    expect(placeAt(parts, 9e9)).toMatchObject({ position: [6, 40], silent: null });
    expect(placeAt([], 0)).toBeNull();
  });
  it('goes the short way over the 180th meridian', () => {
    const [x] = placeAt([[at(0, 179), at(10, -179)]], 7500)!.position;
    expect(x).toBeCloseTo(-179.5);
  });
  it('is right in a long segment', () => {
    const long = [Array.from({ length: 9999 }, (_, i) => at(i, i / 100))];
    expect(placeAt(long, 5_432_500)!.position[0]).toBeCloseTo(54.325);
  });
});

describe('showing the movement', () => {
  const from = (t: number): Playing => ({ t, wait: 0, done: false });
  it('goes on at the chosen speed', () => expect(advance(parts, from(0), 100, 10)).toEqual({ t: 1000, wait: 0, done: false }));
  it('stands in a silence for a moment, then goes on from the next point', () => {
    let p = advance(parts, from(9000), 200, 10);
    expect(placeAt(parts, p.t)?.silent).not.toBeNull();
    let waited = 0;
    while (placeAt(parts, p.t)?.silent && waited < 5000) {
      p = advance(parts, p, 100, 10);
      waited += 100;
    }
    expect(waited).toBeGreaterThanOrEqual(PAUSE - 200);
    expect(waited).toBeLessThanOrEqual(PAUSE + 100);
    expect(p.t).toBeGreaterThanOrEqual(1_000_000);
    expect(p.t).toBeLessThan(1_002_000);
  });
  it('waits as long wherever in the silence it starts', () => {
    expect(advance(parts, from(500_000), 100, 300)).toEqual({ t: 500_000, wait: PAUSE - 100, done: false });
  });
  it('ends at the last point', () => expect(advance(parts, from(1_009_000), 5000, 60)).toEqual({ t: 1_010_000, wait: 0, done: true }));
});

it('a track is read in its segments and thinned out only when it must be', () => {
  const t = readTrack({ segments: [[{ at: '2026-12-25T06:00:00Z', position: [77, 43], speed: 5, heading: null }, { at: 'x' }], [], 4], step: 30, next: '2026-12-25T07:00:00Z' });
  expect(t).toMatchObject({ points: 1, step: 30, more: true });
  expect(t.segments).toHaveLength(1);
  expect(stepFor(3_600_000)).toBe(0);
  for (const h of [6, 24, 168]) expect((h * 3600) / stepFor(h * 3_600_000)).toBeLessThan(10_000);
});

it('ids and access of devices', () => {
  expect(['truck-07', 'a.b:c_1'].every(isDeviceId)).toBe(true);
  expect(['', 'latest', 'ж', 'a/b', 'x'.repeat(65)].some(isDeviceId)).toBe(false);
  // What cannot be read must not look closed.
  expect(readDevices([{ id: 'a', name: null, access: { role: '?' }, created: '2026-12-25T06:00:00Z', last: null }])[0]).toMatchObject({ name: '', access: { role: 'viewer', users: null }, last: null });
});
