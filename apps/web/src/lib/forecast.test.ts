import { expect, test } from 'vitest';
import { imageUrl, readCatalog, readForecast, readThing, timeFor } from './catalog';

const T = (h: number) => Date.UTC(2026, 11, 24, h);
const iso = (h: number) => new Date(T(h)).toISOString().replace('.000Z', 'Z');

const layer = {
  id: 'ecmwf-forecast_rain', geometry: 'raster', origin: 'source', source: { id: 'ecmwf-forecast', name: 'ECMWF' },
  time: { kind: 'forecast', observed: iso(0), fetched: iso(8), issued: iso(0) },
  raster: { version: 4, min_zoom: 0, max_zoom: 7, bbox: [-180, -90, 180, 90], layer: 'rain', times: [{ at: iso(12), since: iso(6) }, { at: iso(6), since: iso(0) }, { at: 'x' }] },
};

test('the time of a forecast is the next one until another is chosen', () => {
  const times = [6, 12, 18].map((h) => ({ at: T(h), since: null }));
  expect(timeFor(times, null, T(7))?.at).toBe(T(12));
  expect(timeFor(times, null, T(12))?.at).toBe(T(12));
  expect(timeFor(times, T(6), T(7))?.at).toBe(T(6));
  // A new run does not have it any more; an old one has nothing ahead.
  expect(timeFor(times, T(0), T(7))?.at).toBe(T(12));
  expect(timeFor(times, null, T(99))?.at).toBe(T(18));
  expect(timeFor([], null, T(7))).toBeNull();
});

test('a picture of a model has its layer and time in the address', () => {
  const l = readCatalog({ layers: [layer] }).layers[0]!;
  expect(l.time?.issued).toBe(T(0));
  expect(l.raster!.times).toEqual([{ at: T(6), since: T(0) }, { at: T(12), since: T(6) }]);
  expect(imageUrl(l, T(12))(3, 5, 2)).toBe('/api/v1/sources/ecmwf-forecast/images/4/3/5/2?layer=rain&time=2026-12-24T12%3A00%3A00.000Z');
  // Of a service of pictures as before.
  const { layer: _, times: __, ...raster } = layer.raster;
  const old = readCatalog({ layers: [{ ...layer, raster }] }).layers[0]!;
  expect(imageUrl(old, null)(3, 5, 2)).toBe('/api/v1/sources/ecmwf-forecast/images/4/3/5/2');
});

test('values without a number are left out, not shown as zero', () => {
  const f = readForecast({ issued: iso(0), status: 'stale', fields: [{ id: 'wind', unit: 'm/s' }], times: [{ at: iso(6), values: { wind: { value: 3, from: 225 }, rain: { value: null }, snow: 5 } }, { at: 'no' }] });
  expect(f.times).toEqual([{ at: T(6), values: { wind: { value: 3, from: 225, since: null } } }]);
  expect(f.status).toBe('stale');
  expect(readForecast(null).times).toEqual([]);
});

test('a code of a report comes with its words', () => {
  const card = readThing({ id: 'UAAA', position: [77, 43], props: [{ id: 'wind_direction', value: 'VRB', unit: '°', texts: { ru: 'переменный' } }, { id: 't', value: 1 }] })!;
  expect(card.props.map((p) => p.texts)).toEqual([{ ru: 'переменный' }, {}]);
});
