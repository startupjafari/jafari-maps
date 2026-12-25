import { describe, expect, it } from 'vitest';
import { buildingsDict } from '../../i18n/buildings';
import { bottomOf, heightColors, heightOf, STEPS, useOf } from './facts';

describe('height of a building', () => {
  it('is given, counted or unknown, and never made up', () => {
    expect(heightOf({ height: '12.5 m', 'building:levels': '9' })).toEqual({ from: 'given', metres: 12.5 });
    expect(heightOf({ height: '12,5' })).toEqual({ from: 'given', metres: 12.5 });
    expect(heightOf({ height: '100 ft' })).toMatchObject({ from: 'given', metres: expect.closeTo(30.48) });
    expect(heightOf({ 'building:levels': '9' })).toEqual({ from: 'levels', metres: 27 });
    for (const a of [{}, { height: 'высокое' }, { height: '99999', 'building:levels': '9' }, { height: '-3' }, { 'building:levels': '5;6' }] as Record<string, string>[])
      expect(heightOf(a), JSON.stringify(a)).toEqual({ from: 'unknown' });
  });
  it('may begin above the ground', () => {
    expect([{ min_height: '9' }, { 'building:min_level': '2' }, { min_height: '0' }, {}].map((a) => bottomOf(a as Record<string, string>))).toEqual([9, 6, null, null]);
  });
});

describe('use of a building', () => {
  const { uses } = buildingsDict.ru;
  it('is said in words, or as the data has it', () => {
    expect(useOf('building=apartments', uses)).toBe('многоквартирный дом');
    expect(useOf('building=detached', uses)).toBe('жилой дом');
    expect(useOf('building=water_tower', uses)).toBe('water tower');
    expect(useOf('building=constructor', uses)).toBe('constructor');
    for (const k of ['building=yes', 'amenity=cafe', undefined]) expect(useOf(k, uses)).toBeNull();
  });
});

it('the colours have an order in both themes', () => {
  const light = (c: string) => [1, 3, 5].reduce((a, i) => a + parseInt(c.slice(i, i + 2), 16) * [0.3, 0.6, 0.1][(i - 1) / 2]!, 0);
  for (const [theme, sign] of [['light', -1], ['dark', 1]] as const) {
    const { steps } = heightColors(theme);
    expect(steps.map((s) => s.from)).toEqual([...STEPS]);
    for (let i = 1; i < steps.length; i++) expect(sign * (light(steps[i]!.color) - light(steps[i - 1]!.color)), `${theme} ${i}`).toBeGreaterThan(10);
  }
});

it('three languages', () => {
  const { kk, ru, en } = buildingsDict;
  for (const d of [kk, en]) {
    expect(Object.keys(d)).toEqual(Object.keys(ru));
    expect(Object.keys(d.uses)).toEqual(Object.keys(ru.uses));
  }
  expect(JSON.stringify(en)).not.toMatch(/[а-яё]/i);
});
