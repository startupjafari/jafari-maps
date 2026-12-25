import { beforeEach, describe, expect, it, vi } from 'vitest';
import { atmosphereDict } from '../../i18n/atmosphere';
import { nav } from '../../lib/nav';
import { restore, settings } from '../../lib/settings';
import { chooseSun, dayPicture, local, moment, moveSun, nightPicture, shown } from './store';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

describe('the chosen time', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
  });
  it('is a day and minutes by the clock of the device, and back', () => {
    const t = new Date(2026, 11, 25, 7, 5).getTime();
    expect(local(t)).toEqual({ day: '2026-12-25', minutes: 425 });
    expect(moment('2026-12-25', 425)).toBe(t);
    for (const bad of ['', '2026-02-30', '1500-01-01', '2100-01-02', '26-1-1']) expect(moment(bad, 0), bad).toBeNull();
  });
  it('goes into the address when the slider stops, and leaves it with another choice', () => {
    chooseSun('at');
    expect(location.hash).toMatch(/t=\d{4}-/);
    moveSun(Date.UTC(2026, 5, 21, 12));
    moveSun(Date.UTC(2026, 5, 21, 13));
    expect(nav.get().time).toBe(Date.UTC(2026, 5, 21, 13));
    expect(location.hash).not.toContain('2026-06-21');
    vi.advanceTimersByTime(300);
    expect(location.hash).toContain('t=2026-06-21T13:00Z');
    chooseSun('now');
    expect(location.hash).not.toContain('t=');
    expect(restore().atmosphere).toMatchObject({ sun: 'now', stars: false, haze: false, picture: false });
    chooseSun('off');
    expect(settings.get().atmosphere.sun).toBe('off');
  });
});

describe('the pictures of the globe', () => {
  const layer = (id: string, o = {}) => ({ id, source: { id }, raster: {}, closed: null, ...o }) as never;
  it('are those two and only when the server has them', () => {
    const list = [layer('gibs-night-lights'), layer('gibs-black-marble'), layer('gibs-true-color'), layer('gibs-blue-marble')];
    expect(dayPicture(list)?.id).toBe('gibs-blue-marble');
    expect(nightPicture(list)?.id).toBe('gibs-black-marble');
    for (const none of [undefined, [], [layer('gibs-black-marble', { raster: null })], [layer('gibs-black-marble', { closed: {} })]]) expect(nightPicture(none)).toBeNull();
  });
  it('leave with the globe', () => {
    expect([shown(2), shown(5.4), shown(6.2), shown(15)]).toEqual([1, 0.5, 0, 0]);
  });
});

it('has its words in three languages', () => {
  const flat = (o: object): [string, string][] => Object.entries(o).flatMap(([k, v]) => (typeof v === 'object' ? flat(v as object).map(([a, b]): [string, string] => [`${k}.${a}`, b]) : [[k, typeof v === 'function' ? v(2016) : v]]));
  const ru = Object.fromEntries(flat(atmosphereDict.ru));
  for (const d of [atmosphereDict.kk, atmosphereDict.en]) expect(flat(d).map(([k]) => k)).toEqual(Object.keys(ru));
  for (const [k, v] of flat(atmosphereDict.en)) expect(v, k).toMatch(/^[^а-яё]+$/i);
  for (const [k, v] of flat(atmosphereDict.kk)) if (!['globe', 'sun'].includes(k)) expect(v, k).not.toBe(ru[k]);
});
