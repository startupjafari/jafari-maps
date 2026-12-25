import { describe, expect, it } from 'vitest';
import en from '../i18n/en';
import kk from '../i18n/kk';
import ru from '../i18n/ru';
import { picturesDict } from '../i18n/pictures';
import { depths, duration, formatOf, goodAddress, guess, hasDays, idFrom, intervals, pointOf, propsFrom, readArea, seconds, shelfOf, type SourceState, summarize, timeFormat, withSeconds } from './sources';

const source = (o: Partial<SourceState> = {}, d: Partial<SourceState['definition']> = {}): SourceState => ({
  definition: {
    id: 'x', names: { ru: 'Х' }, readiness: 'ready', group: 'live', theme: 'air', color: '#6ca8ff', icon: 'wind', shape: 'point', kind: 'observation',
    license: { id: 'CC0-1.0', attribution: '', url: '', store: true, redistribute: true, commercial: true },
    schedule: { every: '1h', fresh_for: '3h', at_least: '15m' }, bbox: [46, 40, 88, 56], ...d,
  },
  builtin: true, enabled: true, every: 3600, has_key: false, status: 'current', blocked: null, current: null, fresh_for: 10_800, last_run: null, next_run: null, bytes_on_disk: 0, by_category: {}, access: null, ...o,
});
const run = (state: 'done' | 'failed', dropped = {}) => ({ id: 1, state, cause: 'schedule', started: 1, finished: 2, bytes: 0, read: 0, dropped, added: 0, changed: 0, removed: 0, version: null, error: null });
const version = (objects: number) => ({ version: 1, created: 1, observed: null, fetched: 1, objects, current: true });

describe('durations', () => {
  it('go both ways', () => {
    expect(['15m', '6h', '30d', '45s'].map(seconds)).toEqual([900, 21_600, 2_592_000, 45]);
    expect([900, 21_600, 2_592_000, 45, 5400].map(duration)).toEqual(['15m', '6h', '30d', '45s', '90m']);
    expect(['', '0m', '-5m', '1w', '1.5h', 'h'].map(seconds)).toEqual([null, null, null, null, null, null]);
  });
  it('offer nothing more often than the owner allows', () => {
    expect(intervals('1h', 7200)[0]).toBe(3600);
    expect(intervals('1h', 7200)).toContain(7200);
    expect(intervals('7m', 420)[0]).toBe(420);
  });
});

describe('times of the server', () => {
  it('are RFC 3339 there and seconds here', () => {
    const answer = [{
      definition: { mapping: { observed: ['props.time'] } }, next_run: '2026-12-04T10:20:30Z',
      current: { version: 3, created: '1970-01-01T00:00:01Z', observed: null, fetched: '1970-01-01T00:00:02.900Z' }, last_run: null,
    }];
    expect(withSeconds(answer)).toEqual([{ definition: { mapping: { observed: ['props.time'] } }, next_run: 1_796_379_630, current: { version: 3, created: 1, observed: null, fetched: 2 }, last_run: null }]);
    // A server of 0.3 sent seconds.
    expect(withSeconds({ started: 5, finished: null })).toEqual({ started: 5, finished: null });
  });
});

describe('the list of sources', () => {
  it('puts each where the person looks for it', () => {
    expect(shelfOf(source())).toBe('on');
    expect(shelfOf(source({ enabled: false }))).toBe('off');
    expect(shelfOf(source({ enabled: false }, { readiness: 'needs_key' }))).toBe('key');
    expect(shelfOf(source({ enabled: false, has_key: true }, { readiness: 'needs_key' }))).toBe('off');
    expect(shelfOf(source({ enabled: false, blocked: 'air_gapped', current: version(3) }, { readiness: 'needs_key' }))).toBe('on');
    expect(shelfOf(source({}, { readiness: 'needs_agreement' }))).toBe('unavailable');
    expect(shelfOf(source({}, { license: { ...source().definition.license, store: false } }))).toBe('unavailable');
  });
  it('adds up what the server said', () => {
    const list = [
      source({ current: version(120), bytes_on_disk: 1000, last_run: run('done', { duplicate: 4, outside: 9 }) }),
      source({ current: version(30), bytes_on_disk: 500, last_run: run('failed') }),
      source({ enabled: false }),
    ];
    expect(summarize(list)).toEqual({ sources: 3, enabled: 2, objects: 150, failed: 1, duplicates: 4, bytes: 1500 });
  });
});

describe('pictures', () => {
  it('are tiles, not objects', () => {
    const list = [source({ current: version(5), bytes_on_disk: 10 }), source({ current: version(72), bytes_on_disk: 20 }, { shape: 'raster' })];
    expect(summarize(list)).toMatchObject({ sources: 2, objects: 5, bytes: 30 });
    const say = (d: typeof ru) => [1, 2, 5, 72].map((v) => d.admin.sources.amount(v, true).replace(/\u00a0/g, ' '));
    expect(say(ru)).toEqual(['1 тайл', '2 тайла', '5 тайлов', '72 тайла']);
    expect(say(kk)).toEqual(['1 тайл', '2 тайл', '5 тайл', '72 тайл']);
    expect(say(en)).toEqual(['1 tile', '2 tiles', '5 tiles', '72 tiles']);
  });
});

describe('a new source', () => {
  it('gets an id and a format from its address', () => {
    expect(idFrom('https://api.example.kz/v1/air.json', [])).toBe('example-air');
    expect(idFrom('https://api.example.kz/v1/air.json', ['example-air'])).toBe('example-air-2');
    expect(idFrom('https://данные.kz/', [])).toMatch(/^[a-z0-9-]{1,48}$/);
    expect(idFrom('http://10.0.0.5:8080/gps.json', [])).toBe('gps');
    expect(idFrom('nonsense', [])).toBe('source');
    expect(formatOf('https://x.kz/a.GeoJSON?key=1')).toBe('geojson');
    expect(formatOf('https://x.kz/ows?SERVICE=WFS&request=GetFeature')).toBe('wfs');
    expect(formatOf('https://x.kz/data.parquet')).toBe('geoparquet');
    expect(formatOf('Плотины.zip')).toBe('shapefile');
    expect(formatOf('a.gpkg')).toBe('geopackage');
    expect(formatOf('a.KMZ')).toBe('kml');
    expect(formatOf('https://x.kz/feed')).toBeNull();
  });
  it('guesses the fields, but not from words that only look like coordinates', () => {
    const fields = [
      { path: 'id', sample: '7' }, { path: 'position.lng', sample: '76,9' }, { path: 'position.lat', sample: '43.2' }, { path: 'title', sample: 'Пост 1' }, { path: 'updated_at', sample: '2026-12-23' },
    ];
    expect(guess(fields)).toEqual({ id: 'id', lon: 'position.lng', lat: 'position.lat', name: 'title', observed: 'updated_at' });
    expect(guess([{ path: 'x', sample: 'left' }, { path: 'y', sample: '' }])).toEqual({});
  });
  it('knows how a time is written', () => {
    expect(['1766480000', '1766480000000', '2026-12-23T10:00:00Z', '2026-12-23 10:00+05:00', '23.12.2026 10:00', '2026-12-23'].map(timeFormat)).toEqual(['unix', 'unix_ms', 'rfc3339', 'rfc3339', null, null]);
  });
  it('makes properties with different ids', () => {
    const made = propsFrom(['a.value', 'b.value', 'v.@unit', 'ветер']);
    expect(made.map((p) => p.id)).toEqual(['value', 'value_2', 'unit', 'field']);
    expect(propsFrom(['a.value'], [{ id: 'pm25', path: 'a.value', names: { ru: 'PM2.5' }, unit: 'мкг/м³' }])).toEqual([{ id: 'pm25', path: 'a.value', names: { ru: 'PM2.5' }, unit: 'мкг/м³' }]);
  });
  it('is asked outside only with encryption', () => {
    expect(goodAddress('https://x.kz/a?bbox={west},{south}', false)).toBe(true);
    expect(goodAddress('http://10.0.0.5:8080/gps', true)).toBe(true);
    for (const a of ['http://x.kz/a', 'ftp://x.kz/a', 'x.kz', '', 'https://user:pass@x.kz/', 'file:///etc/passwd']) expect(goodAddress(a, false), a).toBe(false);
  });
  it('takes an area only when it is one', () => {
    expect(readArea('46, 40, 88, 56')).toEqual([46, 40, 88, 56]);
    expect(['', '1 2 3', '88 40 46 56', '46 40 88 96', 'a b c d'].map(readArea)).toEqual([null, null, null, null, null]);
  });
  it('shows the first point of any geometry', () => {
    expect(pointOf({ type: 'Point', coordinates: [76, 43] })).toEqual([76, 43]);
    expect(pointOf({ type: 'MultiPolygon', coordinates: [[[[1, 2], [3, 4]]]] })).toEqual([1, 2]);
    expect(pointOf({ type: 'Polygon', coordinates: [] })).toBeNull();
  });
});

describe('models and pictures by days', () => {
  it('offer whole days up to the last hour of the model', () => {
    const steps = Array.from({ length: 60 }, (_, i) => (i + 1) * 6);
    const model = { hours: 30, extra: false, has_extra: true, usual: 96, most: 360 };
    expect(depths(source({ model }, { grid: { steps } }))).toEqual([24, 30, 48, 72, 96, 120, 144, 168, 192, 240, 288, 336, 360]);
    expect(depths(source())).toEqual([]);
    // The server refuses more than the model has.
    expect(depths(source({ model: { ...model, hours: 24, usual: 48, most: 48 } }, { grid: { steps: [24, 48, 72] } }))).toEqual([24, 48]);
  });
  it('know which service can be asked for a day', () => {
    const request = (url: string) => ({ format: 'wms' as const, urls: [url] });
    expect(hasDays(source({}, { shape: 'raster', request: request('https://x.org/{day}/{z}/{y}/{x}.png') }))).toBe(true);
    expect(hasDays(source({}, { shape: 'raster', request: request('https://x.org/{z}/{y}/{x}.png') }))).toBe(false);
    expect(hasDays(source({}, { shape: 'raster' }))).toBe(false);
  });
  it('explain every code of a file of pictures in three languages', () => {
    for (const code of ['too_many_days', 'bad_picture', 'bad_format', 'no_records', 'bad_mapping', 'nothing_readable'])
      for (const [lang, d] of Object.entries({ kk, ru, en })) {
        expect((d.admin.sources.problems as Record<string, string>)[code], `${lang} ${code}`).toBeTruthy();
        expect(picturesDict[lang as 'kk'].problems[code], `${lang} ${code}`).toBeTruthy();
      }
  });
});
