import { describe, expect, it } from 'vitest';
import { choiceOf, colors, compared, picked, rank, readBorders, readStatistics } from './statistics';

const indicator = (id: string, years: number[], o = {}) => ({ id, names: { ru: id }, unit: 'people', decimals: 0, period: 'year', years, levels: ['country', 'region', 'city', 'district'], ...o });
const unit = (code: string, level: string, density: (number | null)[], o = {}) => ({ code, level, parent: null, names: { ru: code }, at: [70, 50], area: 10, values: { density }, ...o });
const read = (units: unknown[], indicators: unknown[] = [indicator('density', [2024, 2025], { derived: { of: 'population' } })]) => readStatistics({ indicators, units, map: { sources: [{ attribution: '© OSM' }] } });

describe('statistics', () => {
  const s = read(
    [unit('000000000', 'country', [5, 6]), unit('110000000', 'region', [1, 7]), unit('150000000', 'region', [2, null]), unit('750000000', 'city', [9, 7]), unit('111000000', 'district', [4, 3]), { code: 'x', level: 'planet', at: [1, 1] }],
    [indicator('milk', [2023]), indicator('density', [2024, 2025], { derived: {}, decimals: 1 }), indicator('empty', []), indicator('beds', [2024], { levels: ['country', 'region'] })],
  );
  it('reads what it knows and leaves out the rest', () => {
    expect(s.units).toHaveLength(5);
    expect(s.indicators.map((i) => [i.id, i.derived])).toEqual([['milk', false], ['density', true], ['beds', false]]);
    expect(s.borders).toBe('© OSM');
    expect(readStatistics(null)).toEqual({ indicators: [], units: [], fetched: null, borders: '' });
    expect(readStatistics({ units: 7, indicators: [{ id: 'a', years: 'x' }] }).indicators).toEqual([]);
  });
  it('understands the address and writes it back', () => {
    const of = (c: string[] | true) => {
      const p = picked(s, c)!;
      return [p.indicator.id, p.year, p.level, choiceOf(p)];
    };
    expect(of(true)).toEqual(['density', 2025, 'region', ['density']]);
    expect(of(['density', 'y2024', 'district'])).toEqual(['density', 2024, 'district', ['density', 'y2024', 'district']]);
    // No such year, no such level, no such indicator.
    expect(of(['beds', 'y1999', 'district'])).toEqual(['beds', 2024, 'region', ['beds']]);
    expect(of(['gone'])[0]).toBe('density');
    expect(picked(readStatistics({}), true)).toBeNull();
  });
  it('never makes a zero of a missing value', () => {
    const r = rank(s, picked(s, true)!);
    expect(r.ranked.map((x) => [x.unit.code, x.value, x.place])).toEqual([['110000000', 7, 1], ['750000000', 7, 1]]);
    expect(r.missing.map((u) => u.code)).toEqual(['150000000']);
    // Equal values are one class.
    expect(r.classes).toEqual([{ min: 7, max: 7, count: 2 }]);
  });
  it('makes five classes of about equal size', () => {
    const many = read(Array.from({ length: 20 }, (_, i) => unit(String(i).padStart(9, '0'), 'region', [null, i < 6 ? 1 : i])));
    const r = rank(many, picked(many, true)!);
    expect(r.classes.map((c) => c.count).reduce((a, b) => a + b)).toBe(20);
    expect(r.classes.length).toBeLessThanOrEqual(5);
    for (const x of r.ranked) {
      const c = r.classes[x.class]!;
      expect(x.value >= c.min && x.value <= c.max).toBe(true);
    }
    for (let i = 1; i < r.classes.length; i++) expect(r.classes[i]!.min).toBeGreaterThan(r.classes[i - 1]!.max);
    const even = read(Array.from({ length: 20 }, (_, i) => unit(String(i).padStart(9, '0'), 'region', [null, i])));
    expect(rank(even, picked(even, true)!).classes.map((c) => c.count)).toEqual([4, 4, 4, 4, 4]);
  });
  it('compares with the country', () => {
    const [milk] = s.indicators;
    const rate = { ...milk!, total: false };
    expect(compared({ ...milk!, total: true }, 5, 20)).toEqual({ is: 'share', percent: 25 });
    expect(compared(rate, 12, 10)).toEqual({ is: 'more', percent: expect.closeTo(20) });
    expect(compared(rate, 8, 10)).toEqual({ is: 'less', percent: expect.closeTo(20) });
    expect(compared(rate, 10, 10)).toEqual({ is: 'same' });
    expect(compared({ ...rate, unit: '%', decimals: 1 }, 4.4, 4.6)).toEqual({ is: 'points', points: -0.2 });
    expect(compared(rate, 10, null)).toBeNull();
    expect(compared(rate, 10, 0)).toBeNull();
  });
  it('has different colours for every class in both themes', () => {
    for (const theme of ['dark', 'light'] as const) for (let n = 1; n <= 5; n++) expect(new Set(colors(n, theme)).size).toBe(n);
  });
  it('reads borders and drops the broken', () => {
    const ring = [[70, 50], [71, 50], [71, 51], [70, 50]];
    const b = readBorders({ features: [{ id: 'a', geometry: { coordinates: [[ring], [[[1, 2]]], 'x'] } }, { id: 'b', geometry: { coordinates: [] } }, { id: 3 }, null] });
    expect(b).toEqual({ a: [[ring]] });
    expect(readBorders('x')).toEqual({});
  });
});
