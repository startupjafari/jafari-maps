import type { Bounds } from '@jafari/maps';
import { expect, test } from 'vitest';
import { within } from './box';
import { labelled, scaleOf } from './scale';
import { ageOf, assign, daySpans, mixed, NO_SLOTS, pagesOf, placeOf } from './time';

const legend = (...en: string[]) => en.map((x, i) => ({ color: `#00000${i % 10}`, names: { en: x, ru: x } }));
const H = 3_600_000;
const start = new Date(2026, 11, 24, 6).getTime();
const times = (...hours: number[]) => hours.map((h) => ({ at: start + h * H, since: null }));

test('the bounds of the colours are read from their names', () => {
  expect(scaleOf(legend('below −40 °C', '−40…−30 °C', '−30…0.5 °C', '≥ 0.5 °C'))).toEqual({ unit: '°C', steps: [null, -40, -30, 0.5].map((from, i) => ({ color: `#00000${i}`, from })) });
  expect(scaleOf(legend('0.2…1 mm', '1…2 mm', '≥ 2 mm'))?.steps.map((s) => s.from)).toEqual([0.2, 1, 2]);
  // Names that are not bounds, two units, bounds out of order: a list of names says it better.
  for (const bad of [legend('High risk', 'Low risk'), legend('0…1 mm', '1…2 m'), legend('5…6 mm', '1…2 mm'), legend('0…1 mm'), []]) expect(scaleOf(bad)).toBeNull();
});

test('under many colours only some bounds are written', () => {
  const all = scaleOf(legend('below 0 %', ...Array.from({ length: 15 }, (_, i) => `${i}…${i + 1} %`)))!.steps;
  expect(labelled(all).map(Number).join('')).toBe('0101010101010101');
  expect(labelled(all.slice(1, 6))).toEqual([true, true, true, true, true]);
});

test('the next picture becomes the seen one where it is', () => {
  const [a, b, c] = [1, 2, 3];
  let s = assign(NO_SLOTS, a, b);
  expect(s).toEqual({ main: 0, times: [a, b] });
  s = assign(s, b, null);
  expect(s).toEqual({ main: 1, times: [null, b] });
  s = assign(s, b, c);
  expect(s).toEqual({ main: 1, times: [c, b] });
  // A jump: the seen picture changes its address, the old one stays until the new is loaded.
  expect(assign(s, 9, null)).toEqual({ main: 1, times: [null, 9] });
});

test('two pictures together are as opaque as one', () => {
  for (const o of [0.1, 0.7, 1])
    for (const t of [0, 0.25, 0.5, 0.99, 1]) {
      const { under, over } = mixed(o, t);
      expect(under + over - under * over).toBeCloseTo(o, 10);
      expect(under).toBeGreaterThanOrEqual(0);
    }
});

test('a moment stands on the line of times by its hours', () => {
  const line = times(0, 3, 6, 12);
  expect(placeOf(line, start)).toBe(0);
  expect(placeOf(line, start + 9 * H)).toBeCloseTo(2.5 / 3);
  expect(placeOf(line, start + 12 * H)).toBe(1);
  expect([placeOf(line, start - 1), placeOf(line, start + 13 * H), placeOf(times(0), start)]).toEqual([null, null, null]);
});

test('the days share the slider without a gap', () => {
  const all = times(...Array.from({ length: 21 }, (_, i) => i * 6));
  const days = daySpans(all);
  expect([days[0]!.from, days.at(-1)!.to, days[0]!.first, days.at(-1)!.last]).toEqual([0, 1, 0, 20]);
  expect(days.every((d, i) => d.to > d.from && (!i || (d.from === days[i - 1]!.to && d.first === days[i - 1]!.last + 1)))).toBe(true);
  expect(daySpans([])).toEqual([]);
});

test('a page of the table is of one day and not wider than a phone', () => {
  const pages = pagesOf(times(...Array.from({ length: 14 }, (_, i) => i * 3)));
  expect(pages.flat()).toHaveLength(14);
  for (const p of pages) {
    expect(p.length).toBeLessThanOrEqual(4);
    expect(new Set(p.map((x) => new Date(x.at).getDate())).size).toBe(1);
  }
});

test('an old run is called old even if the server does not say it', () => {
  const run = { issued: start, freshFor: 36 * H, status: 'local' as const };
  expect(ageOf(run, start + 96 * H, start + 5 * H)).toEqual({ old: false, over: false });
  expect(ageOf(run, start + 96 * H, start + 37 * H)).toEqual({ old: true, over: false });
  expect(ageOf(run, start + 24 * H, start + 25 * H)).toEqual({ old: true, over: true });
  expect(ageOf({ ...run, status: 'stale' }, start + 96 * H, start + 5 * H).old).toBe(true);
});

test('the wind is asked for where the model is, on either side of the 180th meridian', () => {
  const kz: Bounds = [46, 40, 88, 56];
  expect(within([60, 30, 100, 50], kz)).toEqual([60, 40, 88, 50]);
  expect(within([0, 40, 30, 56], kz)).toBeNull();
  expect(within([-180, -85, 180, 85], kz)).toEqual(kz);
  const world: Bounds = [-180, -90, 180, 90];
  expect(within([170, 50, 195, 60], world)).toEqual([170, 50, 195, 60]);
  expect(within([170, 50, 195, 60], [-179, 40, -160, 70])).toEqual([-179, 50, -165, 60]);
});
