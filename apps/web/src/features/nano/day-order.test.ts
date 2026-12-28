import { describe, expect, it } from 'vitest';
import { driveOf, exact, planVisits, searched, type Trip } from './day-order';

/** Places on a plane; the way back is a little longer, as with streets of one direction. */
function town(n: number, seed: number): (number | null)[][] {
  let s = seed;
  const next = () => (s = (s * 48271) % 2147483647) / 2147483647;
  const at = Array.from({ length: n }, () => [next() * 1800, next() * 1800] as const);
  return at.map((a, i) => at.map((b, k) => (i === k ? 0 : Math.hypot(a[0] - b[0], a[1] - b[1]) * (1 + ((i * 7 + k * 3) % 5) / 20))));
}
const trip = (times: Trip['times'], o: Partial<Trip> = {}): Trip => ({ times, start: 0, idle: true, back: false, stay: 0, most: Infinity, ...o });
function* orders(list: number[]): Generator<number[]> {
  if (list.length < 2) return void (yield list);
  for (const x of list) for (const rest of orders(list.filter((y) => y !== x))) yield [x, ...rest];
}

describe('the order of a day', () => {
  it('is the best of all orders there are', () => {
    for (let seed = 1; seed <= 12; seed++) {
      const times = town(7, seed);
      for (const o of [{}, { back: true }, { start: null }, { back: true, start: null }]) {
        const t = trip(times, o);
        const mine = planVisits(t);
        let best = Infinity;
        for (const p of orders([1, 2, 3, 4, 5, 6])) best = Math.min(best, driveOf(times, [0, ...p], t.back));
        if (t.start === null && !t.back) for (const p of orders([0, 1, 2, 3, 4, 5, 6])) best = Math.min(best, driveOf(times, p, false));
        expect(mine.drive).toBeCloseTo(best, 6);
        expect([...mine.order].sort()).toEqual([0, 1, 2, 3, 4, 5, 6]);
      }
    }
  });

  it('is nearly always as good when there are too many to try them all', () => {
    let same = 0;
    for (let seed = 1; seed <= 40; seed++) {
      const times = town(12, seed);
      const t = trip(times, { back: seed % 2 === 0, start: seed % 3 ? 0 : seed % 2 ? null : 0 });
      const rest = times.map((_, i) => i).filter((i) => i !== t.start);
      const [a, b] = [exact(t, rest), searched(t, rest)].map((o) => driveOf(times, o, t.back)) as [number, number];
      expect(b).toBeGreaterThan(a - 1e-6);
      expect(b / a).toBeLessThan(1.05);
      if (b - a < 1e-6) same++;
    }
    expect(same).toBeGreaterThan(35);
  });

  it('visits as many as there is time for, and names the rest', () => {
    for (let seed = 1; seed <= 10; seed++) {
      const times = town(7, seed);
      const t = trip(times, { stay: 1800, most: 4 * 3600 });
      const { order, left, drive } = planVisits(t);
      const lasts = (o: number[]) => driveOf(times, o, false) + 1800 * (o.length - 1);
      expect(drive + 1800 * (order.length - 1)).toBeLessThanOrEqual(t.most);
      expect(order.length + left.length).toBe(7);
      // Not one more fits in any order.
      if (left.length) expect([...orders([1, 2, 3, 4, 5, 6])].some((p) => lasts([0, ...p.slice(0, order.length)]) <= t.most)).toBe(false);
    }
  });

  it('does the same for thirty places, quickly', () => {
    const times = town(30, 5);
    const began = performance.now();
    const all = planVisits(trip(times, { back: true }));
    const took = performance.now() - began;
    expect(new Set(all.order).size).toBe(30);
    const some = planVisits(trip(times, { stay: 1800, most: 8 * 3600 }));
    expect(some.order[0]).toBe(0);
    expect(some.left.length).toBeGreaterThan(10);
    expect(some.drive + 1800 * (some.order.length - 1)).toBeLessThanOrEqual(8 * 3600);
    expect(took).toBeLessThan(1500);
    console.info(`thirty places: ${took.toFixed(1)} ms`);
  });

  it('leaves out what no road leads to', () => {
    const times = town(5, 3);
    for (let i = 0; i < 5; i++) if (i !== 3) [times[i]![3], times[3]![i]] = [null, i % 2 ? 5 : null];
    const { order, cut, left } = planVisits(trip(times, { start: null }));
    expect([cut, left]).toEqual([[3], []]);
    expect(order).toHaveLength(4);
  });

  it('has nothing to do when there is no time at all', () => {
    expect(planVisits(trip(town(4, 1), { stay: 9999, most: 10 }))).toMatchObject({ order: [0], left: [1, 2, 3], drive: 0 });
  });
});
