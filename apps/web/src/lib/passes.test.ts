import { describe, expect, it } from 'vitest';
import { passesDict } from '../i18n/passes';
import { height, otherClock, readPasses, side, sorted, told } from './passes';

const look = (minute: number, azimuth: number, elevation: number) => ({ time: new Date(Date.UTC(2026, 11, 26, 13, minute)).toISOString(), azimuth, elevation });
const lit = { start: look(3, 270, 40), highest: look(4, 200, 60), end: look(6, 135, 10) };
const pass = (o: object) => ({ id: 25544, name: 'ISS (ZARYA)', kind: 'station', start: look(0, 300, 10), highest: look(4, 200, 60), end: look(6, 135, 10), lit: null, eye: false, ...o });

describe('passes', () => {
  it('leaves out what is broken and promises no sight without light', () => {
    const p = readPasses({ to: '2026-12-28T00:00:00Z', passes: [pass({}), pass({ highest: null }), pass({ eye: true }), 7], always: [{ id: 1, name: 'KAZSAT-3', kind: 'kazakhstan', azimuth: 190, elevation: 31 }, {}], outdated: null });
    expect(p.passes.map((x) => x.eye)).toEqual([false, false]);
    expect(p.always.map((x) => x.elevation)).toEqual([31]);
    expect(readPasses(null)).toMatchObject({ passes: [], always: [], outdated: [], source: null });
  });

  it('tells of the part that is seen, first of those that are', () => {
    const { passes } = readPasses({ passes: [pass({}), pass({ eye: true, lit }), pass({ start: null, end: null, id: 5 })] });
    expect(told(passes[1]!).start!.azimuth).toBe(270);
    const at = Date.UTC(2026, 11, 26, 13, 5);
    expect([sorted(passes, at).seen.length, sorted(passes, at).rest.length]).toEqual([1, 2]);
    // What is over is gone, what has no end is not.
    expect(sorted(passes, at + 120_000)).toMatchObject({ seen: [], rest: [{ id: 5 }] });
  });

  it('puts directions and heights into words', () => {
    expect([0, 22, 23, 180, 359].map(side)).toEqual([0, 0, 1, 4, 0]);
    expect([10, 30, 60, 89].map(height)).toEqual([0, 1, 2, 3]);
    expect(passesDict.ru.way(6, 3)).toBe('с запада на юго-восток');
    expect(passesDict.kk.way(6, 3)).toBe('батыстан оңтүстік-шығысқа');
    expect(passesDict.en.stays(4)).toBe('in the south');
  });

  it('knows a place with another clock', () => {
    const own = (-new Date().getTimezoneOffset() / 60) * 15;
    expect([own, own + 10, own + 45, own - 170, own + 360].map((x) => otherClock(x))).toEqual([false, false, true, true, false]);
  });
});
