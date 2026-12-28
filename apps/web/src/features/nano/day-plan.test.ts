import { describe, expect, it } from 'vitest';
import { clockAt, nights, timesOf, windowOf, zoneAt } from './day-plan';

const at = (s: string) => Date.parse(`${s}+05:00`);
const plain = { leave: null, until: null, day: null };
const hours = (w: { from: number; to: number }) => [w.from, w.to].map((x) => new Date(x + 5 * 3_600_000).toISOString().slice(0, 16));

describe('the day of a round', () => {
  it.each([
    ['before nine it is today', '2026-12-26T07:10', plain, 0, ['2026-12-26T09:00', '2026-12-26T18:00']],
    ['later it is tomorrow', '2026-12-26T10:10', plain, 1, ['2026-12-27T09:00', '2026-12-27T18:00']],
    ['today was said, so off at once', '2026-12-26T10:10', { ...plain, day: { ahead: 0 } }, 0, ['2026-12-26T10:15', '2026-12-26T18:00']],
    ['an evening goes over midnight', '2026-12-26T10:10', { ...plain, leave: 20 * 60 }, 0, ['2026-12-26T20:00', '2026-12-27T05:00']],
    ['hours that were said', '2026-12-26T22:00', { leave: 8 * 60, until: 20 * 60, day: { ahead: 1 } }, 1, ['2026-12-27T08:00', '2026-12-27T20:00']],
    // The 26th is a Saturday.
    ['the same day of the week, but over', '2026-12-26T10:10', { ...plain, day: { week: 6 } }, 7, ['2027-01-02T09:00', '2027-01-02T18:00']],
    ['a day of the week', '2026-12-26T10:10', { ...plain, day: { week: 1 } }, 2, ['2026-12-28T09:00', '2026-12-28T18:00']],
  ] as const)('%s', (_, now, ask, ahead, want) => {
    const w = windowOf(ask, at(now), 5);
    expect([w.ahead, hours(w)]).toEqual([ahead, want]);
  });
  it('knows the hour of a place', () => {
    expect(zoneAt([76.9, 43.2], 0, 5)).toEqual({ hours: 5, guessed: false });
    expect(zoneAt([13.4, 52.5], 0, 1)).toEqual({ hours: 1, guessed: false });
    expect(zoneAt([139.7, 35.7], 0, 5)).toEqual({ hours: 9, guessed: true });
    expect(clockAt(at('2026-12-26T09:05'), 5)).toBe('09:05');
    expect(nights(at('2026-12-26T23:00'), at('2026-12-27T00:10'), 5)).toBe(1);
  });
  it('adds ways and stays', () => {
    const legs = [{ distance: 1000, duration: 601 }, { distance: 2000, duration: 1200 }];
    const list = (idle: boolean) => timesOf([2, 0, 1], legs, 0, 30, idle).map((v) => [v.place, v.arrive / 60_000, v.leave / 60_000]);
    expect(list(true)).toEqual([[2, 0, 0], [0, 11, 41], [1, 61, 91]]);
    expect(list(false)).toEqual([[2, 0, 30], [0, 41, 71], [1, 91, 121]]);
  });
});
