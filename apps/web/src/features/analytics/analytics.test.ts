import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { analyticsDict } from '../../i18n/analytics';
import { weatherDict } from '../../i18n/weather';
import type { FeatureCollection } from '../../lib/geofiles';
import { bodyOf, getHexes, type HexRequest } from './api';
import { drawFlows, fitting, flowsOf, numbersOf, restOf, WIDEST, widthOf } from './flows';
import { asked, classAt, digitsOf, heightsOf, readHexes, scaleOf, snapped } from './model';
import { ranges, valued } from './words';

const plain = (s: string) => s.replace(/\u00a0/g, ' ');
const answer = { cells: ['8820e60003fffff', '8820e60007fffff'], values: [3, 12], unit: 'count', resolution: 8, max: 12, total: 15, layers: [{ id: 'food', total: 15 }], partial: false, truncated: false, estimated: false, sources: [{ id: 'osm', observed: '2026-12-14T01:00:01Z' }] };

describe('an answer', () => {
  it('is read with its unit and what it says of itself', () => {
    expect(readHexes({ ...answer, estimated: true, without_people: 23 })).toMatchObject({ unit: 'count', resolution: 8, total: 15, estimated: true, withoutPeople: 23, sources: [{ id: 'osm' }] });
  });
  it('with cells and values that do not go in pairs is none', () => {
    for (const bad of [null, [], { ...answer, values: [1] }, { ...answer, values: ['3', 4] }, { ...answer, values: [1, -1] }, { ...answer, cells: [1, 2] }, { ...answer, unit: 7 }]) expect(readHexes(bad)).toBeNull();
  });
});

describe('the scale', () => {
  it('has round bounds, the least and the most that occur, and puts every value into its class', () => {
    const values = [1, 1, 1, 2, 3, 4, 7, 8, 12, 30, 55, 380];
    const s = scaleOf(values, 'dark')!;
    expect(s.from[0]).toBe(1);
    expect(s.max).toBe(380);
    expect(s.from.length).toBeLessThanOrEqual(6);
    expect(new Set(s.colors).size).toBe(s.from.length);
    for (const v of values) {
      const i = classAt(s.from, v);
      expect(v).toBeGreaterThanOrEqual(s.from[i]!);
      if (i + 1 < s.from.length) expect(v).toBeLessThan(s.from[i + 1]!);
    }
  });
  it('holds for equal, tiny and huge values, and for none', () => {
    expect(scaleOf([], 'light')).toBeNull();
    expect(scaleOf([5, 5, 5], 'light')).toMatchObject({ from: [5], max: 5 });
    for (const values of [[0.0001, 0.02, 900, 20_000], [1e-7, 1e9], [0, 0, 3]]) {
      const { from, colors } = scaleOf(values, 'dark')!;
      expect(from).toEqual([...from].sort((a, b) => a - b));
      expect(new Set(from).size).toBe(from.length);
      expect(colors).toHaveLength(from.length);
    }
  });
  it('is written without gaps for whole numbers and with all the digits of the server', () => {
    expect(ranges('ru', 'count', [1, 2, 5, 10], 380)).toEqual(['1', '2–4', '5–9', '10–380']);
    expect(ranges('ru', 'per_km2', [0.02, 0.5], 1.234)).toEqual(['от 0,02 до 0,5', 'от 0,5 до 1,23']);
    expect(plain(valued('ru', 'per_1000_people', 343.74))).toBe('343,74 на 1000 жителей');
    expect(plain(valued('ru', 'count', 21))).toBe('21 объект');
    expect(plain(valued('ru', 'people_per_km2', 0.017602))).toBe('0,017602 чел. на км²');
    expect(plain(valued('en', 'per_parsec', 2))).toBe('2 per_parsec');
    expect(digitsOf(0, 3)).toBe(0);
  });
  it('makes columns proportional to the values', () => {
    const [a, b] = heightsOf([10, 20], 20, 5);
    expect(b).toBe(a! * 2);
    expect(heightsOf([1], 1, 1e9)[0]).toBe(1e6);
    expect(heightsOf([0], 0, 5)).toEqual([0]);
  });
});

describe('the window', () => {
  it('is the same after a small move and never smaller than what is seen', () => {
    const [a, b] = [snapped([76.61, 43.01, 77.19, 43.49], 10.1), snapped([76.62, 43.02, 77.2, 43.5], 10.1)];
    expect(a).toEqual(b);
    expect(a.bbox[0]).toBeLessThanOrEqual(76.61);
    expect(a.bbox[3]).toBeGreaterThanOrEqual(43.49);
    expect(a.bbox[2] - a.bbox[0]).toBeLessThan(0.58 + 4 * (360 / 2 ** 11));
  });
  it('goes over the 180th meridian as the server writes it, and once round the earth at most', () => {
    const [w, , e] = asked(snapped([170, 50, 195, 60], 4).bbox);
    expect(w).toBeGreaterThan(e);
    expect(Math.min(w, e)).toBeGreaterThanOrEqual(-180);
    expect(snapped([-200, -85, 200, 85], 0.4).bbox).toEqual([-180, -85, 180, 85]);
  });
});

describe('a request', () => {
  const r: HexRequest = { dataset: 'world', bbox: [76, 43, 77, 44], zoom: 11, measure: 'count', layers: { education: ['school'], food: true }, words: { food: ' кафе ' } };
  const calls: RequestInit[] = [];
  let next: () => Response;
  beforeEach(() => {
    calls.length = 0;
    vi.stubGlobal('fetch', async (_: string, o: RequestInit) => (calls.push(o), next()));
  });
  afterEach(() => vi.unstubAllGlobals());

  it('names the layers with their filters, and none for people', () => {
    expect(bodyOf(r)).toEqual({ dataset: 'world', bbox: [76, 43, 77, 44], resolution: 'auto', zoom: 11, measure: 'count', layers: [{ id: 'education', categories: ['school'], q: '' }, { id: 'food', categories: [], q: 'кафе' }] });
    expect(bodyOf({ ...r, measure: 'population', resolution: 4 })).toMatchObject({ resolution: 4, layers: [] });
  });
  it('is repeated with the tag of the answer, which then need not come again', async () => {
    next = () => new Response(JSON.stringify(answer), { headers: { etag: '"a"' } });
    const first = await getHexes(r);
    next = () => new Response(null, { status: 304 });
    expect(await getHexes(r)).toBe(first);
    expect((calls[1]!.headers as Record<string, string>)['if-none-match']).toBe('"a"');
    next = () => new Response(JSON.stringify({ error: { code: 'no_population_data', message: '' } }), { status: 409 });
    await expect(getHexes({ ...r, measure: 'population' })).rejects.toMatchObject({ code: 'no_population_data', status: 409 });
    next = () => new Response('{}', { status: 200 });
    await expect(getHexes({ ...r, zoom: 3 })).rejects.toMatchObject({ code: 'bad_response' });
  });
});

describe('flows', () => {
  const line = (properties: Record<string, string | number>, n = 2) => ({ type: 'Feature' as const, properties, geometry: { type: 'LineString' as const, coordinates: Array.from({ length: n }, (_, i) => [70 + i, 45] as [number, number]) } });
  const data: FeatureCollection = { type: 'FeatureCollection', features: [line({ name: 'a', weight: 10 }), line({ weight: 40, trips: 2 }, 3), line({ weight: -5 }), line({ name: 'd' }), { type: 'Feature', properties: { weight: 99, staff: 4 }, geometry: { type: 'Point', coordinates: [1, 2] } }] };
  it('are made of lines with a number, and of nothing else', () => {
    expect(numbersOf(data)).toEqual([{ key: 'weight', lines: 3 }, { key: 'trips', lines: 1 }]);
    const { flows, without } = flowsOf(data, 'weight');
    expect(flows.map((f) => [f.index, f.value])).toEqual([[1, 40], [0, 10]]);
    expect(without).toBe(2);
    expect(flowsOf(data, 'constructor').flows).toEqual([]);
    expect(restOf(data, 'weight').features).toHaveLength(3);
  });
  it('are as wide as their numbers; two points make an arc', () => {
    expect(widthOf(20, 40)).toBe(WIDEST / 2);
    const { arcs, ways, of } = drawFlows(flowsOf(data, 'weight').flows, 'dark', '#000000');
    expect(arcs).toMatchObject({ arc: true, widths: [WIDEST / 4] });
    expect(ways).toMatchObject({ arc: false, widths: [WIDEST] });
    expect(of.ways[0]!.index).toBe(1);
  });
  it('keep to what the engine takes, the largest first', () => {
    const { flows } = flowsOf(data, 'weight');
    expect(fitting(flows, { lines: 1, points: 100 }).map((f) => f.value)).toEqual([40]);
    expect(fitting(flows, { lines: 9, points: 4 })).toHaveLength(1);
  });
});

it('the words are there in three languages', () => {
  const flat = (o: object, path = ''): [string, unknown][] => Object.entries(o).flatMap(([k, v]) => (typeof v === 'object' ? flat(v as object, `${path}${k}.`) : [[path + k, v] as [string, unknown]]));
  for (const d of [analyticsDict, { ru: weatherDict.ru.particles, kk: weatherDict.kk.particles, en: weatherDict.en.particles }]) {
    const ru = new Map(flat(d.ru));
    for (const l of ['kk', 'en'] as const) {
      expect(flat(d[l]).map(([k]) => k)).toEqual([...ru.keys()]);
      for (const [k, v] of flat(d[l])) if (typeof v === 'string') (expect(v, k).not.toBe(''), l === 'en' ? expect(v, k).not.toMatch(/[а-яё]/i) : v.split(' ').length > 2 && expect(v, k).not.toBe(ru.get(k)));
    }
  }
});
