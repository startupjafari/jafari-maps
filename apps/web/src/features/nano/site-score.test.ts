import { describe, expect, it } from 'vitest';
import { choose, coverage, markAll, type Sites } from './site-score';

const at = (i: number): [number, number] => [76.9 + i * 0.02, 43.2];
/** Cells in a row, 1.6 km from each other. */
const town = (people: number[], rivals: number[], stops: number[]): Sites => ({
  resolution: 9, radius: 700, cells: people.map((_, i) => `${i}`), centres: people.map((_, i) => at(i)), own: people.map((p) => p / 15), people, counts: { rivals, stops }, nearest: rivals.map((n) => (n ? 100 : null)),
  totals: { rivals: 0, stops: 0 }, population: 1, estimated: true, sources: [],
});

describe('the mark of a place', () => {
  it('goes up with people and stops and down with rivals', () => {
    const s = town([10_000, 10_000, 10_000, 5000, 300], [0, 4, 0, 0, 0], [5, 5, 1, 5, 5]);
    const { score, each } = markAll(s, [40, 35, 25], ['stops']);
    expect(each[1]).toBe(2000);
    expect(score[0]).toBe(100);
    expect(score[0]).toBeGreaterThan(score[1]!);
    expect(score[0]).toBeGreaterThan(score[2]!);
    expect(score[0]).toBeGreaterThan(score[3]!);
    // A factory with a bus stop at its gate.
    expect(score[4]).toBeNull();
    expect(choose(s, { score, each }, 3)[0]).toBe(0);
  });
  it('without anything that brings people by the weights are still a hundred', () => {
    const { score } = markAll(town([8000, 4000], [0, 0], [0, 0]), [40, 35, 25], ['stops']);
    expect(score[0]).toBeCloseTo(100);
  });
  it('does not advise one place twice', () => {
    const s = town([9000, 9000, 9000], [0, 0, 0], [1, 1, 1]);
    s.centres = [at(0), [76.9005, 43.2], at(1)];
    expect(choose(s, markAll(s, [40, 35, 25], ['stops']), 5)).toEqual([0, 2]);
  });
  it('a yard of a factory between houses is not advised', () => {
    const s = town([9000, 8000], [0, 0], [1, 1]);
    s.own[0] = 20;
    expect(choose(s, markAll(s, [40, 35, 25], ['stops']), 5)).toEqual([1]);
  });
  it('sees that the map is not complete', () => {
    const others = [{ name: 'a', objects: 300, people: 1e6 }, { name: 'b', objects: 100, people: 5e5 }, { name: 'c', objects: 3, people: 10 }];
    expect(coverage({ objects: 25, people: 1e6 }, others)!.times).toBeCloseTo(10);
    expect(coverage({ objects: 0, people: 1e6 }, others)!.times).toBe(Infinity);
    expect(coverage({ objects: 250, people: 1e6 }, others)!.times).toBeCloseTo(1);
    expect(coverage({ objects: 250, people: 1e6 }, [])).toBeNull();
  });
});
