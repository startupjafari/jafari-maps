import { describe, expect, it } from 'vitest';
import { spaceDict } from '../i18n/space';
import { aheadText, countdown, fieldText, plannedText, type Precision, readPlanned, readStorms } from './planned';

const { ru, kk, en } = spaceDict;
const text = (at: string, precision: Precision | null) => plannedText({ at: Date.parse(at), precision, over: false }, ru, 'ru').replaceAll('\u00a0', ' ');

describe('a time to come', () => {
  it('is not more exact than the source knows', () => {
    // The source writes the last day of the span.
    expect(text('2027-01-31T00:00:00Z', 'month')).toBe('январь 2027');
    expect(text('2027-03-31T00:00:00Z', 'quarter')).toBe('1-й квартал 2027');
    expect(text('2027-06-30T00:00:00Z', 'half_year')).toBe('1-е полугодие 2027');
    expect(text('2027-06-30T00:00:00Z', 'fiscal_year')).toBe('2027 финансовый год');
    expect(text('2029-12-31T00:00:00Z', 'decade')).toBe('2020-е годы');
    for (const p of ['day', 'week', null] as const) {
      expect(text('2027-01-29T00:00:00Z', p)).toMatch(/29 янв/);
      expect(text('2027-01-29T00:00:00Z', p)).not.toMatch(/\d:\d/);
    }
    expect(text('2027-01-29T10:20:00Z', 'minute')).toMatch(/:20/);
    expect(text('2027-01-29T10:00:00Z', 'hour')).toMatch(/^около .*:00/);
    expect(plannedText({ at: Date.parse('2027-01-31T00:00:00Z'), precision: 'month', over: false }, kk, 'kk')).toBe('2027 жылғы қаңтар');
  });
  it('is read with care', () => {
    expect(readPlanned({ at: 'soon' })).toBeNull();
    expect(readPlanned(null)).toBeNull();
    expect(readPlanned({ at: '2027-01-01T00:00:00Z', precision: 'eon' })).toEqual({ at: Date.UTC(2027, 0, 1), precision: null, over: false });
  });
  it('is counted down', () => {
    expect(countdown(3_723_900, ru)).toBe('01:02:03');
    expect(countdown(2 * 86_400_000 + 1000, ru).replace('\u00a0', ' ')).toBe('2 дня 00:00:01');
    expect(countdown(-5, ru)).toBe('00:00:00');
  });
});

describe('the magnetic field in words', () => {
  const s = readStorms({
    now: { from: '2026-12-25T18:00:00Z', field: 'calm', storm: null },
    ahead: [
      { from: '2026-12-26T00:00:00Z', field: 'storm', storm: 1 },
      { from: '2026-12-27T03:00:00Z', field: 'storm', storm: 2 },
      { from: '2026-12-27T06:00:00Z', field: 'storm', storm: 2 },
      { from: 'never', field: 'storm', storm: 5 },
    ],
  });
  it('names the strongest storm and its beginning', () => {
    expect(fieldText(s.now!, ru)).toBe('спокойно');
    expect(aheadText(s.ahead, ru, 'ru')).toMatch(/^буря G2, 27 дек/);
    expect(aheadText(s.ahead, en, 'en')).toMatch(/storm G2/);
    expect(aheadText([{ from: 0, field: 'restless', storm: null, predicted: true }], ru, 'ru')).toBe('временами неспокойно');
    expect(aheadText([], ru, 'ru')).toBe('');
  });
});
