import { expect, test } from 'vitest';
import { tourDict } from '../../i18n/tour';
import type { Hit } from '../../lib/api';
import { CITIES, cityOf } from './cities';
import { aroundHere, fromSpace, MOST, placeByPlace, readScene, readScenes, shotOf } from './scenes';

const camera = { center: [76.9453, 43.2383] as [number, number], zoom: 11, bearing: 30, pitch: 20 };

test('what is kept in the browser is not trusted', () => {
  expect(readScene({ ...camera, id: 'a', name: 'Алматы', globe: true, way: 4, hold: 5, orbit: 90, sun: Date.UTC(2026, 5, 21) })).toEqual({ ...camera, id: 'a', name: 'Алматы', globe: true, way: 4, hold: 5, orbit: 90, sun: Date.UTC(2026, 5, 21) });
  for (const bad of [null, 'x', [], {}, { center: [1] }, { center: [76, 143], zoom: 3 }, { center: [76, 43], zoom: 'near' }]) expect(readScene(bad)).toBeNull();
  const s = readScene({ center: [76, 43, 9], zoom: 99, bearing: -90, pitch: 1e9, way: 'long', hold: -5, orbit: NaN, sun: 1e300, name: 'я'.repeat(500) })!;
  expect(s).toMatchObject({ center: [76, 43], zoom: 22, bearing: 270, pitch: 70, way: 5, hold: 0, orbit: 0, sun: null, globe: false });
  expect(s.name).toHaveLength(80);
  expect(readScenes('x')).toEqual([]);
  expect(readScenes(Array(200).fill({ ...camera, id: 'same' }))).toHaveLength(MOST);
  expect(new Set(readScenes([{ ...camera, id: 'a' }, { ...camera, id: 'a' }]).map((x) => x.id)).size).toBe(2);
});

test('a scene is a shot of the map', () => {
  const s = readScene({ ...camera, id: 'a', name: '', hold: 0 })!;
  // The way takes as long as it needs.
  expect(shotOf(s)).toEqual({ ...camera, hold: 0 });
  // An orbit without a time has its usual pace.
  expect(shotOf({ ...s, orbit: 90 })).toEqual({ ...camera, orbit: 90 });
  expect(shotOf({ ...s, way: 2, hold: 3, sun: 5 })).toEqual({ ...camera, ms: 2000, hold: 3000, sun: new Date(5) });
});

test('ready shows are of the place that is on the map', () => {
  const [globe, here] = fromSpace('x', camera);
  expect([globe!.globe, globe!.zoom]).toEqual([true, 2]);
  expect(here).toMatchObject({ center: camera.center, zoom: 12, bearing: 30, pitch: 50 });
  expect(fromSpace('x', { ...camera, center: [-170, 80] })[0]!.center).toEqual([150, 50]);
  expect(aroundHere('x', camera)).toMatchObject([{ ...camera, pitch: 55, orbit: 360 }]);
  const places = [{ name: 'A', position: [76, 43] as [number, number] }, { name: 'B', position: [71, 51] as [number, number] }];
  expect(placeByPlace(places, 13).map((s) => [s.name, s.center])).toEqual([['A', [76, 43]], ['B', [71, 51]]]);
});

test('a city is taken from the map, not from the list', () => {
  const hit = (more: object) => ({ id: 'n1', class: 'city', name: 'Алматы қаласы', position: [76.94, 43.23], ...more }) as Hit;
  const [, almaty] = CITIES;
  expect(cityOf(almaty!, [hit({ class: 'poi' }), hit({ position: [71, 51] }), hit({})])).toEqual({ name: 'Алматы қаласы', position: [76.94, 43.23] });
  expect(cityOf(almaty!, [hit({ class: 'street' })])).toBeNull();
});

test('three languages', () => {
  const { kk, ru, en } = tourDict;
  for (const d of [kk, en]) expect(Object.keys(d)).toEqual(Object.keys(ru));
  const flat = (d: typeof ru) => Object.values(d).map((v) => (typeof v === 'string' ? v : (v as (...a: string[]) => string)('8', '9')));
  expect(flat(en).join()).not.toMatch(/[а-яё]/i);
});
