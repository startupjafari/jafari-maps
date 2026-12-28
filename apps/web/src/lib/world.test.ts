import type { Camera, DatasetInfo } from '@jafari/maps';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { worldDict } from '../i18n/world';
import { datasets, loadDatasets } from './data';
import { createStore } from './store';
import { followRegion, landsOf, ownerOf, world } from './world';

const set = (id: string, version: string, bbox: DatasetInfo['bbox'], more = {}): DatasetInfo => ({ id, version, bbox, min_zoom: 0, max_zoom: 14, capabilities: ['tiles'], ...more });
const kz = set('kazakhstan', '261221', [46, 40, 88, 56]);
const kg = set('kyrgyzstan', '261220', [69, 39, 81, 44]);
const old = set('almaty', '1', [76, 43, 77, 44]);
const whole = set('world', 'w1', [-180, -85, 180, 85], { composite: true });
const info = { version: 'w1', base: set('world-base', '5', [-180, -85, 180, 85]), members: [kz, kg], apart: ['almaty'], missing: [] };

let answers: Record<string, unknown>;
const asked: string[] = [];
beforeEach(() => {
  answers = { '/api/v1/datasets': [old, kz, kg, whole], '/api/v1/world': info };
  asked.length = 0;
  vi.stubGlobal('fetch', async (url: string) => {
    asked.push(url);
    const body = answers[url.split('?')[0]!];
    return new Response(JSON.stringify(body ?? { error: { code: 'unknown_dataset', message: '' } }), { status: body ? 200 : 404 });
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
  world.set({ info: null, region: null });
});

it('opens the world, and an old link to a country only says where', async () => {
  await loadDatasets(null);
  expect(datasets.get()).toMatchObject({ current: whole, home: whole.bbox, error: null });
  await loadDatasets('kyrgyzstan');
  expect(datasets.get()).toMatchObject({ current: whole, home: kg.bbox });
  // A map that is not a part of the world is still a map of its own.
  await loadDatasets('almaty');
  expect(datasets.get()).toMatchObject({ current: old, home: null });
});

it('shows the only country whole', async () => {
  answers['/api/v1/world'] = { ...info, members: [kz] };
  await loadDatasets(null);
  expect(datasets.get()).toMatchObject({ current: whole, home: kz.bbox });
});

it('shows a country at the 180th meridian without the rest of the world', async () => {
  const frame: DatasetInfo['bbox'] = [176.8, -21, 181.9, -12];
  const fiji = set('fiji', '1', [-180, -21, 180, -12], { frame });
  answers['/api/v1/datasets'] = [fiji, kz, whole];
  answers['/api/v1/world'] = { ...info, members: [kz, fiji] };
  await loadDatasets('fiji');
  expect(datasets.get().home).toEqual(frame);
});

it('works as before without a world', async () => {
  answers['/api/v1/datasets'] = [kz];
  await loadDatasets('kazakhstan');
  expect(datasets.get()).toMatchObject({ current: kz, home: null });
  expect(asked).toEqual(['/api/v1/datasets']);
});

it('does not call parts of a country countries', () => {
  const maps = [
    { id: 'us-west', countries: ['US'] },
    { id: 'us-south', countries: ['US'] },
    { id: 'israel-and-palestine', countries: ['IL', 'PS'] },
    { id: 'old', countries: null },
    { id: 'older', countries: [] },
  ];
  expect(landsOf(maps)).toBe(5);
  expect(landsOf([])).toBe(0);
  expect(worldDict.ru.installed(218, 250)).toBe('Установлено карт: 218. Стран и территорий на них: 250');
});

it('knows whose object it is', () => {
  world.set({ info: info as never });
  expect(ownerOf(whole, 'kyrgyzstan')).toBe(kg);
  expect(ownerOf(whole, undefined)).toBe(whole);
  expect(ownerOf(kz, 'kyrgyzstan')).toBe(kz);
});

it('asks about the middle of the map once it rests', async () => {
  vi.useFakeTimers();
  answers['/api/v1/world/at'] = { dataset: null, names: null, country: { ru: 'Китай' }, routing: false };
  const camera = createStore<Camera>({ center: [87, 44], zoom: 10, bearing: 0, pitch: 0 });
  const stop = followRegion(camera);
  camera.set({ center: [88, 44] });
  await vi.advanceTimersByTimeAsync(1000);
  expect(asked).toEqual(['/api/v1/world/at?lat=44.0000&lon=88.0000']);
  expect(world.get().region?.country?.ru).toBe('Китай');
  camera.set({ zoom: 2 });
  await vi.advanceTimersByTimeAsync(1000);
  expect(world.get().region).toBeNull();
  expect(asked).toHaveLength(1);
  stop();
});
