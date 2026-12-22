import { describe, expect, it } from 'vitest';
import { clock, openNow, parseHours } from './hours';

describe('opening hours', () => {
  it('reads the common forms', () => {
    expect(parseHours('24/7')?.[3]).toEqual([[0, 1440]]);
    expect(parseHours('Mo-Fr 09:00-18:00; Sa 10:00-14:00; Su off')).toEqual([...Array(5).fill([[540, 1080]]), [[600, 840]], []]);
    expect(parseHours('09:00-13:00, 14:00-20:00')?.[6]).toEqual([[540, 780], [840, 1200]]);
    expect(parseHours('Fr-Mo 10:00-12:00')?.map((d) => d.length)).toEqual([1, 0, 0, 0, 1, 1, 1]);
    expect(parseHours('Mo-Su,PH 08:00-02:00')?.[0]).toEqual([[480, 1560]]);
  });
  it.each(['sunrise-sunset', 'Mo-Fr 09:00+', 'Dec 25 off', 'by appointment', 'Mo[1] 10:00-12:00', 'Mo-Fr 25:00-26:00', '', 'off'])('does not guess "%s"', (s) => expect(parseHours(s)).toBeNull());
  it('knows the local time of the place, not of the browser', () => {
    const w = parseHours('Mo-Fr 09:00-18:00')!;
    // Tuesday 22 December 2026, 04:30 UTC is 09:30 in Kazakhstan.
    expect(openNow(w, 300, new Date('2026-12-22T04:30:00Z'))).toEqual({ day: 1, open: true, until: 1080 });
    expect(openNow(w, 300, new Date('2026-12-22T03:30:00Z'))).toEqual({ day: 1, open: false, until: 540 });
    expect(openNow(w, 300, new Date('2026-12-22T14:00:00Z'))).toEqual({ day: 1, open: false, until: null });
  });
  it('counts the hours after midnight to the day before', () => {
    const w = parseHours('Fr 20:00-03:00')!;
    expect(openNow(w, 0, new Date('2026-12-26T01:00:00Z'))).toEqual({ day: 5, open: true, until: 180 });
    expect(openNow(w, 0, new Date('2026-12-26T03:00:00Z')).open).toBe(false);
    expect(clock(1560)).toBe('02:00');
  });
});
