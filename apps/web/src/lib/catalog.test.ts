import { describe, expect, it } from 'vitest';
import en from '../i18n/en';
import ru from '../i18n/ru';
import { isBase, layerParam, nameOf, ownClasses, readCatalog, readMarks, readThing } from './catalog';
import { datasetDate } from './data';
import { exact, isDay, relative, timeOf } from './freshness';
import { markTitle, thingTitle } from './thingName';

const plain = (s: string) => s.replace(/\u00a0/g, ' ');

describe('the catalogue', () => {
  it('survives an answer it does not know', () => {
    expect(readCatalog(null)).toEqual({ preparing: false, counted: null, groups: [], layers: [] });
    expect(readCatalog({ counted: [3, 218] }).counted).toEqual({ of: 3, all: 218 });
    for (const counted of [[218, 218], [3], ['3', 218], 3, null]) expect(readCatalog({ counted }).counted).toBeNull();
    const { layers } = readCatalog({ layers: [{ id: 'quakes', status: 'exploded', geometry: 'cube', color: 'red', time: { kind: 'x', observed: 'never' }, categories: 7 }, { id: '../x' }, 5] });
    expect(layers).toHaveLength(1);
    expect(layers[0]).toMatchObject({ id: 'quakes', status: 'local', geometry: 'point', color: '#6ca8ff', categories: [], count: null, time: { kind: 'reference', observed: null } });
  });
  it('reads the pictures of other days, newest first, and lives without them', () => {
    const raster = { version: 41, min_zoom: 0, max_zoom: 4, bbox: [-180, -85, 180, 85] };
    const versions = [{ version: 40, at: '2026-12-23', current: false }, { version: 41, at: '2026-12-24', current: true }, { version: 39, at: 'x' }, { at: '2026-12-22' }, 7];
    const [a, b] = readCatalog({ layers: [{ id: 'day', theme: 'satellite', geometry: 'raster', raster: { ...raster, versions } }, { id: 'old', geometry: 'raster', raster }] }).layers;
    expect(a).toMatchObject({ theme: 'satellite', raster: { versions: [{ version: '41', at: Date.UTC(2026, 11, 24), current: true }, { version: '40', current: false }] } });
    expect(b).toMatchObject({ theme: null, raster: { versions: [] } });
  });
  it('has the name of a source in every language, or the only one', () => {
    const { layers } = readCatalog({ layers: [{ id: 'a', source: { id: 'a', name: 'Snow', names: { ru: 'Снег', xx: 'no' } } }, { id: 'b', source: { id: 'osm', name: 'OpenStreetMap' } }] });
    expect(layers.map((l) => nameOf(l.source!.names, 'ru', l.source!.name))).toEqual(['Снег', 'OpenStreetMap']);
  });
  it('knows every status and both ways to write a time', () => {
    for (const status of ['current', 'local', 'stale', 'unavailable', 'empty']) expect(readCatalog({ layers: [{ id: 'a', status }] }).layers[0]!.status).toBe(status);
    expect(timeOf('2026-12-23T09:00:00Z')).toBe(timeOf(Date.UTC(2026, 11, 23, 9) / 1000));
    expect([timeOf(null), timeOf(''), timeOf('soon')]).toEqual([null, null, null]);
  });
  it('tells parts of the map from marks, and does not hide what is not its own', () => {
    const [water, food, roads] = readCatalog({
      layers: [
        { id: 'water', origin: 'map', geometry: 'area', classes: ['lake'] },
        { id: 'food', origin: 'map', geometry: 'point', classes: ['cafe', 'poi_other'] },
        { id: 'roadworks', origin: 'map', geometry: 'line' },
      ],
    }).layers;
    expect([water, food, roads].map((l) => isBase(l!))).toEqual([true, false, false]);
    expect(ownClasses(food!)).toEqual(['cafe']);
  });
  it('drops links that are not links and marks that are nowhere', () => {
    expect(readThing({ id: '1', position: [70, 45], page: 'javascript:alert(1)', props: [{ id: 'x', value: null }, { id: 'y', value: 0 }] })).toMatchObject({ page: null, props: [{ id: 'y', value: 0 }] });
    expect(readThing({ id: '1' })).toBeNull();
    const a = readMarks({ layers: { a: { marks: [{ at: [70, 45], n: 1, id: 'n1' }, { at: [700, 45] }, { at: null }], shapes: [{ type: 'line', coordinates: [[[1, 2], [3, 4]]], id: 's' }, { type: 'area', coordinates: [[1, 2]] }] } } }).a!;
    expect(a.marks).toHaveLength(1);
    expect(a.shapes).toMatchObject([{ id: 's', areas: [] }]);
    expect(a.total).toBe(2);
  });
  it('asks for subcategories as the server reads them', () => {
    expect([layerParam('education', ['school', 'college']), layerParam('banks', true)]).toEqual(['education:school+college', 'banks']);
  });
});

describe('freshness', () => {
  const now = Date.UTC(2026, 11, 23, 12);
  const MIN = 60_000;
  const say = (ms: number) => plain(relative(ms, ru, 'ru', now));
  it('says how long ago, and how soon for a forecast', () => {
    expect([10_000, 5 * MIN, 21 * MIN, 59.6 * MIN, 47 * 60 * MIN, 49 * 60 * MIN].map((d) => say(now - d))).toEqual(['только что', '5 минут назад', '21 минуту назад', '1 час назад', '47 часов назад', '2 дня назад']);
    expect(say(now + 3 * 60 * MIN)).toBe('через 3 часа');
    expect(plain(relative(now - MIN, en, 'en', now))).toBe('1 minute ago');
  });
  it('gives the date when it was long ago, and an hour only where there is one', () => {
    expect(say(now - 400 * 1440 * MIN)).toMatch(/2025/);
    expect(exact(Date.UTC(2026, 11, 21), 'ru')).not.toMatch(/:/);
    expect(exact(now, 'ru')).toMatch(/:/);
    expect([isDay(Date.UTC(2026, 11, 22)), isDay(now)]).toEqual([true, false]);
  });
  it('reads the day of the map from its version', () => {
    expect(new Date(datasetDate('261221-platform')!).getDate()).toBe(21);
    expect([datasetDate('269921'), datasetDate('v2'), datasetDate(undefined), datasetDate('2612211')]).toEqual([null, null, null, null]);
  });
});

describe('titles of earthquakes', () => {
  const [quakes, air] = readCatalog({
    layers: [
      { id: 'emsc', same_event: 'earthquakes', categories: [{ id: 'm0', names: { ru: 'Менее 3' } }, { id: 'm4', names: { ru: '4–4,9' } }] },
      { id: 'air', categories: [] },
    ],
  }).layers;
  const card = (magnitude: unknown) => readThing({ id: '1', position: [70, 45], names: { en: 'EASTERN UZBEKISTAN' }, props: [{ id: 'magnitude', value: magnitude }] })!;
  const digits = (v: number) => v.toLocaleString('ru', { maximumFractionDigits: 1 });
  it('are ours, and the words of the source stay apart', () => {
    expect(thingTitle(card(4.62), quakes, 'ru', ru, digits)).toEqual({ title: 'Землетрясение 4,6', original: 'EASTERN UZBEKISTAN' });
    expect(thingTitle(card(-0.3), undefined, 'en', en, String).title).toBe('Earthquake \u22120.3');
    // An unknown magnitude is not made up.
    expect(thingTitle(card(null), quakes, 'ru', ru, digits).title).toBe('Землетрясение');
  });
  it('leave other things alone', () => {
    expect(thingTitle(card(4), air, 'ru', ru, digits)).toEqual({ title: 'EASTERN UZBEKISTAN', original: '' });
    expect(markTitle({ name: 'Almaty Intl', category: null }, air!, 'ru', ru)).toEqual({ title: 'Almaty Intl', original: '' });
  });
  it('of marks give the class, not a number', () => {
    expect(markTitle({ name: 'X', category: 'm0' }, quakes!, 'ru', ru)).toEqual({ title: 'Землетрясение, магнитуда менее 3', original: 'X' });
    expect(markTitle({ name: 'X', category: 'm9' }, quakes!, 'ru', ru).title).toBe('Землетрясение');
  });
});

it('a name without a language is shown when there is no other', () => {
  expect(nameOf({ und: 'Meilerhütte' }, 'ru', 'Webcam')).toBe('Meilerhütte');
  expect(nameOf({ und: 'Praha', en: 'Prague' }, 'kk', '')).toBe('Prague');
  expect(nameOf({}, 'ru', 'Webcam')).toBe('Webcam');
});
