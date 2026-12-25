import { expect, test } from 'vitest';
import { pictureDate } from '../../i18n/satellite';
import { imageUrl, readCatalog, readDates } from '../../lib/catalog';
import { dayOf, deepest, isPicture, metresPerPixel, seenFrom, shownAt } from './days';

const layer = (raster: object = {}, more: object = {}) =>
  readCatalog({
    layers: [{ id: 'hls', origin: 'source', geometry: 'raster', theme: 'satellite', status: 'local', source: { id: 'gibs-hls', name: 'HLS' }, time: { kind: 'observation', observed: '2026-09-10T00:00:00Z' },
      raster: { version: 3, min_zoom: 8, max_zoom: 8, bbox: [46, 40, 88, 56], detail: { bbox: [76, 43, 78, 44], max_zoom: 12 }, dated: 'day', places: true, versions: [{ version: 1, at: '2019-06-25' }, { version: 3, at: '2026-09-10', current: true }, { version: 2, at: '2023-07-04' }], ...raster }, ...more }],
  }).layers[0]!;
const days = readDates({ days: [{ version: 2, at: '2023-07-04', cloud: 0.012, covered: 1, zoom: 12 }, { version: 1, at: '2019-06-25', cloud: 7, zoom: null }, { version: 9, at: 'no' }] });
const at = (s: string) => Date.parse(s);

test('the days of a place are read, nonsense is not', () => {
  expect(days.map((d) => [d.version, d.cloud, d.covered, d.zoom])).toEqual([['2', 0.012, 1, 12], ['1', null, null, null]]);
  expect(readDates(null)).toEqual([]);
});

test('a chosen day is shown while the server keeps it', () => {
  const r = layer().raster;
  expect(dayOf(r, '1')?.at).toBe(at('2019-06-25'));
  expect(dayOf(r, 'gone')?.version).toBe('3');
  expect(dayOf(r, undefined)?.version).toBe('3');
  expect(imageUrl(layer(), null, '1')(8, 182, 93)).toBe('/api/v1/sources/gibs-hls/images/1/8/182/93');
  expect(dayOf(layer({ versions: [] }).raster, '1')).toBeNull();
});

test('the date of a picture is the date of the place, not the chosen one', () => {
  expect(shownAt(days, at('2026-09-10'))).toMatchObject({ is: 'day', exact: false, day: { version: '2' } });
  expect(shownAt(days, at('2023-07-04'))).toMatchObject({ is: 'day', exact: true });
  expect(shownAt(days, at('2015-01-01'))).toMatchObject({ is: 'later', first: { version: '1' } });
  expect(shownAt([], at('2026-09-10'))).toEqual({ is: 'nothing' });
});

test('detail is said for the place', () => {
  const r = layer().raster!;
  expect(deepest(r, [77, 43.5])).toBe(12);
  expect(deepest(r, [60, 50])).toBe(8);
  expect(deepest(r, [77, 43.5], 11)).toBe(11);
  expect(metresPerPixel(0, 0)).toBeCloseTo(156_543, 0);
  expect(metresPerPixel(60, 10)).toBeCloseTo(76.4, 1);
  expect(seenFrom(r)).toBe(6);
});

test('a picture of the Earth is not a forecast nor an empty source', () => {
  expect(isPicture(layer())).toBe(true);
  expect(isPicture(layer({ times: [{ at: '2026-12-24T06:00:00Z' }] }))).toBe(false);
  expect(isPicture(layer({}, { status: 'empty' }))).toBe(false);
  expect(isPicture(layer({}, { theme: 'weather' }))).toBe(false);
});

test('a date is as exact as the picture', () => {
  expect(pictureDate('ru', at('2004-08-01'), 'month')).toBe('август 2004');
  expect(pictureDate('kk', at('2004-08-01'), 'month')).toBe('2004 ж. тамыз');
  expect(pictureDate('en', at('2012-01-01'), 'year')).toBe('2012');
  // The year of Landsat begins in December.
  expect(pictureDate('ru', at('2000-12-01'), 'year')).toBe('декабрь 2000 – ноябрь 2001');
  // By UTC, wherever the reader is.
  expect(pictureDate('kk', at('2026-08-01'), 'day')).toMatch(/^01\.08\.2026|^1\.08\.2026/);
});
