import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { nextAtmosphere, sunAt } from '../dist/atmosphere.js';
import { checkSelected, flattenColors } from '../dist/buildings.js';
import { BadTile, TileLoader } from '../dist/loader.js';
import { MapsApiError, createClient } from '../dist/client.js';
import { flatten, parseColor } from '../dist/overlay.js';
import { CLASS_NAMES, OVERLAY_ICONS, checkClasses } from '../dist/names.js';
import { PictureLoader, checkPicture, sameTiles } from '../dist/picture.js';
import { PALETTE_NAMES, flattenPalettes } from '../dist/palette.js';
import { Sharpness } from '../dist/quality.js';

const tick = () => new Promise((r) => setTimeout(r, 5));

function setup(answer) {
  const log = [];
  const calls = [];
  const prepared = [];
  const sink = {
    ready: (...a) => log.push(['ready', ...a.slice(0, 3)]),
    empty: (...a) => log.push(['empty', ...a]),
    broken: (...a) => log.push(['broken', ...a]),
    error: (e) => log.push(['error', e.code]),
  };
  const time = { now: 0 };
  const preparer = {
    prepare: async (z, blob, x, y) => {
      prepared.push([z, x, y]);
      if (new Uint8Array(blob)[0] === 9) throw new BadTile('bad');
      return { prepared: new Uint8Array(1), blob };
    },
    close() {},
  };
  const request = (url, o) => {
    calls.push(url);
    return new Promise((ok, fail) => {
      o.signal.addEventListener('abort', () => (log.push(['abort', url]), fail(new DOMException('', 'AbortError'))));
      const r = answer(url);
      if (r) ok(r);
    });
  };
  const loader = new TileLoader((z, x, y) => `${z}/${x}/${y}`, {}, preparer, sink, request, () => time.now);
  return { loader, log, calls, time, prepared };
}
const body = (...b) => new Response(new Uint8Array(b));

test('tiles are loaded in order, a few at a time, and cancelled when not needed', async () => {
  const s = setup(() => null);
  s.loader.update(Uint32Array.from(Array.from({ length: 30 }, (_, i) => [5, i, 0]).flat()));
  assert.equal(s.calls.length, 10);
  assert.equal(s.calls[0], '5/0/0');
  s.loader.update(Uint32Array.from([5, 3, 0, 5, 40, 0]));
  assert.equal(s.log.filter((l) => l[0] === 'abort').length, 9);
  assert.deepEqual(s.calls.slice(10), ['5/40/0']);
  s.loader.close();
});

test('empty, ready and damaged tiles', async () => {
  const s = setup((u) => ({ '1/0/0': new Response(null, { status: 204 }), '1/1/0': body(1), '1/0/1': body(9) })[u]);
  s.loader.update(Uint32Array.from([1, 0, 0, 1, 1, 0, 1, 0, 1]));
  await tick();
  assert.deepEqual(s.log.toSorted(), [['broken', 1, 0, 1], ['empty', 1, 0, 0], ['error', 'tile'], ['ready', 1, 1, 0]]);
});

test('a server that limits its clients is left alone for the time it names', async () => {
  let limited = true;
  const s = setup(() => (limited ? new Response('', { status: 429, headers: { 'retry-after': '2' } }) : body(1)));
  s.loader.update(Uint32Array.from([1, 0, 0]));
  await tick();
  s.time.now = 1900;
  s.loader.update(Uint32Array.from([1, 0, 0, 1, 1, 0]));
  assert.deepEqual([s.calls.length, s.log], [1, []], 'nor for other tiles, and it is not an outage');
  limited = false;
  s.time.now = 2001;
  s.loader.update(Uint32Array.from([1, 0, 0, 1, 1, 0]));
  await tick();
  assert.deepEqual(s.log.toSorted(), [['ready', 1, 0, 0], ['ready', 1, 1, 0]]);
  s.loader.close();
});

test('failures are retried later and reported once', async () => {
  let up = false;
  const s = setup(() => (up ? body(1) : new Response('', { status: 503 })));
  const want = Uint32Array.from([1, 0, 0, 1, 1, 0]);
  s.loader.update(want);
  await tick();
  assert.deepEqual(s.log, [['error', 'network']]);
  assert.equal(s.calls.length, 2);
  s.loader.update(want);
  assert.equal(s.calls.length, 2, 'not before the pause is over');
  up = true;
  s.time.now = 1100;
  s.loader.update(want);
  await tick();
  assert.equal(s.log.filter((l) => l[0] === 'ready').length, 2);
  s.loader.close();
});

test('a refused request is not a network error', async () => {
  const s = setup(() => new Response('', { status: 401 }));
  s.loader.update(Uint32Array.from([1, 0, 0]));
  await tick();
  assert.deepEqual(s.log, [['error', 'unauthorized']]);
  s.loader.close();
});

test('colours', () => {
  assert.deepEqual([...parseColor('#fff', 0.5)], [1, 1, 1, 0.5]);
  assert.deepEqual([...parseColor('#ff000080')].map((v) => +v.toFixed(2)), [1, 0, 0, 0.5]);
  for (const bad of ['red', '#12', '#ggg', '']) assert.throws(() => parseColor(bad), TypeError);
});

test('overlay shapes', () => {
  const base = { color: '#000' };
  const one = flatten({ ...base, type: 'line', coordinates: [[1, 2], [3, 4]] });
  assert.deepEqual([[...one.coords], [...one.parts]], [[1, 2, 3, 4], [2]]);
  const ring = [[0, 0], [1, 0], [1, 1]];
  assert.deepEqual([...flatten({ ...base, type: 'fill', coordinates: [ring, ring] }).polygons], [2]);
  assert.deepEqual([...flatten({ ...base, type: 'fill', coordinates: [[ring, ring], [ring]] }).polygons], [2, 1]);
  assert.deepEqual([...flatten({ ...base, type: 'points', coordinates: ring }).parts], [3]);
  assert.deepEqual([...flatten({ ...base, type: 'line', coordinates: [] }).coords], []);
  assert.throws(() => flatten({ ...base, type: 'line', coordinates: [[1, Infinity]] }), TypeError);
});

test('kinds of tiles with the same place are different tiles', async () => {
  const s = setup(() => body(1));
  // A map tile, a terrain tile and contour lines.
  s.loader.update(Uint32Array.from([5, 1, 2, 37, 1, 2, 69, 1, 2]));
  await tick();
  assert.deepEqual(s.calls, ['5/1/2', '37/1/2', '69/1/2']);
  assert.deepEqual(s.prepared, [[5, 1, 2], [37, 1, 2], [69, 1, 2]]);
  assert.equal(s.log.filter((l) => l[0] === 'ready').length, 3);
  s.loader.close();
});

test('labels of points: one for each, with a colour of their own or without', () => {
  const base = { type: 'points', coordinates: [[1, 2], [3, 4]], color: '#fff' };
  assert.equal(flatten(base).labels, null);
  const plain = flatten({ ...base, labels: ['Луна-9', ''] }).labels;
  assert.deepEqual([plain.names, plain.ink.length], [['Луна-9', ''], 0]);
  assert.deepEqual([...flatten({ ...base, labels: ['a', 'b'], labelColor: '#ff0000' }).labels.ink], [1, 0, 0, 1]);
  assert.throws(() => flatten({ ...base, labels: ['a'] }), TypeError);
});

test('rings: parts are flattened and checked', () => {
  const rings = { parts: [[{ color: 1, count: 6 }, { color: 0, count: 4 }], [], [{ color: 0, count: 2 }]], colors: ['#fff', '#ff000080'], background: '#0f1622d0', track: '#ffffff40' };
  const base = { type: 'points', coordinates: [[1, 2], [3, 4], [5, 6]], counts: [10, 1, 2], color: '#fff' };
  const r = flatten({ ...base, rings }).rings;
  assert.deepEqual([[...r.ends], [...r.partColors], [...r.partCounts]], [[2, 2, 3], [1, 0, 0], [6, 4, 2]]);
  assert.deepEqual([...r.colors], [255, 255, 255, 255, 255, 0, 0, 128]);
  assert.equal(flatten(base).rings, null);
  const bad = [{ parts: [[]] }, { colors: ['#fff'] }, { parts: [[{ color: 0, count: -1 }], [], []] }, { track: 'red' }];
  for (const b of bad) assert.throws(() => flatten({ ...base, rings: { ...rings, ...b } }), TypeError);
  const inks = flatten({ ...base, textColors: ['#fff', '#000', '#ff0000'] }).style.inks;
  assert.deepEqual([...inks], [255, 255, 255, 255, 0, 0, 0, 255, 255, 0, 0, 255]);
  assert.throws(() => flatten({ ...base, textColors: ['#fff'] }), TypeError);
  assert.throws(() => flatten({ ...base, rings, cluster: true }), TypeError);
  assert.throws(() => flatten({ ...base, counts: undefined, rings }), TypeError);
});

test('groups of points: options are checked', () => {
  const points = (cluster) => flatten({ type: 'points', coordinates: [[71, 51]], color: '#fff', cluster });
  assert.equal(points(undefined).cluster, null);
  assert.equal(points(false).cluster, null);
  assert.deepEqual(points(true).cluster, { radius: 48, maxZoom: 16, minPoints: 2, textColor: new Float32Array([1, 1, 1, 1]) });
  assert.equal(points({ radius: 20, textColor: '#000' }).cluster.radius, 20);
  for (const bad of [{ radius: 0 }, { radius: NaN }, { maxZoom: 40 }, { minPoints: 1 }, { textColor: 'red' }]) assert.throws(() => points(bad), TypeError);
});

test('looks of single points: lists are complete and names repeat', () => {
  const coordinates = [[71, 51], [72, 51], [73, 51]];
  const make = (more) => flatten({ type: 'points', color: '#fff', coordinates, ...more });
  assert.equal(make({}).style, null);
  assert.equal(make({}).width, 10);
  const s = make({ counts: [1, 5, 1], colors: ['#f00', '#0f0', '#f00'], widths: [4, 8, 12.5], icons: ['cafe', '', 'cafe'], opacity: 0.5 });
  assert.equal(s.width, 22);
  assert.deepEqual([...s.style.counts], [1, 5, 1]);
  assert.deepEqual([...s.style.colors], [255, 0, 0, 128, 0, 255, 0, 128, 255, 0, 0, 128]);
  assert.deepEqual([...s.style.widths], [4, 8, 12.5]);
  assert.deepEqual([[...s.style.icons], s.style.names], [[1, 0, 1], ['cafe']]);
  assert.deepEqual([...make({ counts: [1, 2, 3], textColor: '#000', cluster: true }).cluster.textColor], [0, 0, 0, 1]);
  const many = flatten({ type: 'points', color: '#fff', coordinates: Array(400).fill([0, 0]), icons: Array.from({ length: 400 }, (_, i) => `n${i}`) });
  assert.equal(many.style.icons[399], 0);
  for (const bad of [{ counts: [1] }, { counts: [1, -1, 1] }, { counts: [1, NaN, 1] }, { widths: [1, 2, 900] }, { colors: ['red', '#fff', '#fff'] }, { icons: [] }])
    assert.throws(() => make(bad), TypeError, JSON.stringify(bad));
  const ring = [[0, 0], [1, 0], [1, 1]];
  assert.equal(flatten({ type: 'fill', color: '#000', coordinates: [[ring, ring], [ring]], colors: ['#fff', '#000'] }).style.colors.length, 8);
  assert.equal(flatten({ type: 'line', color: '#000', coordinates: [ring, ring], colors: ['#fff', '#000'] }).style.colors.length, 8);
  assert.throws(() => flatten({ type: 'line', color: '#000', coordinates: ring, colors: ['#fff', '#000'] }), TypeError);
});

test('names of classes and signs', () => {
  assert.ok(CLASS_NAMES.includes('river') && CLASS_NAMES.includes('cafe') && !CLASS_NAMES.includes('sky'));
  assert.ok(OVERLAY_ICONS.includes('plug') && new Set(OVERLAY_ICONS).size === OVERLAY_ICONS.length);
  assert.deepEqual(checkClasses(['river', 'lake']), ['river', 'lake']);
  for (const bad of [['river', 'woods'], ['halo'], 'river', ['constructor']]) assert.throws(() => checkClasses(bad), TypeError);
});

const image = (more) => ({ url: (z, x, y) => `api/v1/i/1/${z}/${x}/${y}`, minZoom: 3, maxZoom: 6, bounds: [46, 40, 87, 55], ...more });

test('pictures: options are checked and only the own server is asked', () => {
  const page = 'https://app.example.kz/admin/';
  assert.equal(checkPicture(image(), 'https://maps.example.kz/', page).url(3, 1, 2), 'https://maps.example.kz/api/v1/i/1/3/1/2');
  assert.equal(checkPicture(image({ url: () => '/x' }), '', page).url(3, 1, 2), 'https://app.example.kz/x');
  const bad = [{ url: () => 'https://elsewhere.org/1' }, { url: () => '//elsewhere.org/1' }, { url: 'x' }, { minZoom: 7 }, { maxZoom: 23 }, { minZoom: 1.5 }, { bounds: [87, 40, 46, 55] }, { bounds: [1, 2, NaN, 3] }, { opacity: NaN }];
  assert.deepEqual(['both', 'left', 'right', undefined].map((side) => checkPicture(image({ side }), '', page).side), [0, 1, 2, 0]);
  assert.throws(() => checkPicture(image({ side: 'top' }), '', page), TypeError);
  for (const b of bad) assert.throws(() => checkPicture(image(b), 'https://maps.example.kz', page), TypeError, JSON.stringify(b));
  const make = (more) => checkPicture(image(more), 'https://maps.example.kz', page);
  assert.ok(sameTiles(make(), make({ opacity: 0.2, order: 4 })));
  assert.ok(!sameTiles(make(), make({ url: (z, x, y) => `api/v1/i/2/${z}/${x}/${y}` })));
  assert.ok(!sameTiles(make(), make({ maxZoom: 7 })));
  // The part with deeper tiles belongs to the layer: it does not come and go with the view. Fading asks for nothing.
  const detail = { bounds: [60, 41, 70, 50], maxZoom: 9 };
  assert.deepEqual([...make({ detail }).detail], [60, 41, 70, 50, 9]);
  assert.ok(sameTiles(make({ detail }), make({ detail: { ...detail }, fade: [5.5, 6.5] })));
  assert.ok(!sameTiles(make(), make({ detail })) && !sameTiles(make({ detail }), make({ detail: { ...detail, maxZoom: 8 } })));
  assert.deepEqual([[...make({ fade: [6.2, 4.6] }).fade], [...make().fade]], [[6.2, 4.6], []]);
  for (const b of [{ fade: [1] }, { fade: [1, NaN] }, { detail: { bounds: [2, 0, 1, 1], maxZoom: 9 } }, { detail: { ...detail, maxZoom: 40 } }]) assert.throws(() => make(b), TypeError, JSON.stringify(b));
});

test('pictures: tiles, gaps, damage, and silence after the layer is gone', async () => {
  const log = [];
  const files = { 'http://m/api/v1/i/1/3/0/0': body(1), 'http://m/api/v1/i/1/3/1/0': new Response(null, { status: 404 }), 'http://m/api/v1/i/1/3/2/0': body(9) };
  const seen = [];
  const request = (url, o) => {
    seen.push(o.headers.Authorization);
    return files[url] ? Promise.resolve(files[url]) : new Promise((_, no) => o.signal.addEventListener('abort', () => (log.push('abort'), no(new DOMException('', 'AbortError')))));
  };
  const pool = {
    prepare: async (z, blob) => {
      assert.equal(z, 99);
      if (new Uint8Array(blob)[0] === 9) throw new BadTile('bad');
      return { prepared: new Uint8Array(4), blob };
    },
    close: () => log.push('closed'),
  };
  const sink = { tile: (z, x, y, rgba) => log.push([x, rgba.length]), error: (e) => log.push(e.code), late: null };
  const loader = new PictureLoader(checkPicture(image(), 'http://m', 'http://m/'), { Authorization: 'k' }, pool, sink, request);
  loader.update(Uint32Array.from([3, 0, 0, 3, 1, 0, 3, 2, 0, 3, 3, 0]));
  await tick();
  assert.deepEqual(log.map(String).toSorted(), ['0,4', '1,0', '2,0', 'tile']);
  assert.ok(seen.every((k) => k === 'k'));
  log.length = 0;
  loader.close();
  await tick();
  assert.deepEqual(log, ['abort'], 'the shared workers stay');
});

test('a palette is checked as a whole', () => {
  const { dark, light } = flattenPalettes({ dark: { forest: '#010203', motorway: { color: '#fff', outline: '#000' }, cafe: '#00f' } });
  assert.deepEqual(dark.names, ['forest', 'motorway', 'motorway', 'cafe']);
  assert.deepEqual([...dark.parts], [0, 0, 1, 2]);
  assert.deepEqual([...dark.colors], [0x010203, 0xffffff, 0, 0xff]);
  assert.equal(light.names.length, 0);
  assert.equal(flattenPalettes(null).dark.names.length, 0);
  assert.ok(PALETTE_NAMES.includes('building_wall'));
  for (const bad of [{ dark: { woods: '#fff' } }, { dark: { forest: 'green' } }, { dark: { forest: { outline: '#fff' } } }, { dark: { forest: '#ffffff80' } }, { dark: { forest: 5 } }, { dark: { constructor: '#fff' } }, { night: {} }])
    assert.throws(() => flattenPalettes(bad), TypeError, JSON.stringify(bad));
});

function play(s, frames, gap, cost = 3) {
  let changed = 0;
  for (let i = 0; i < frames; i++) if (s.frame((play.now += gap), cost, true)) changed++;
  return changed;
}
play.now = 0;

test('a weak GPU gets fewer pixels, and a strong one keeps them', () => {
  const s = new Sharpness('auto', { ratio: 2, memory: 8 });
  assert.equal(play(s, 300, 16), 0);
  assert.equal(s.ratio, 2);
  assert.equal(play(s, 48, 50), 2);
  assert.equal(s.ratio, 1.1);
  // Fluent again: one careful step up, and never again after it has failed.
  assert.equal(play(s, 200, 16), 1);
  assert.equal(s.ratio, 1.5);
  assert.equal(play(s, 30, 50), 1);
  assert.equal(play(s, 2000, 16), 0);
  assert.equal(s.ratio, 1.1);
  s.moved(1);
  assert.equal(s.ratio, 1);
});

test('a map that stands has all its pixels whatever it moves with', () => {
  const s = new Sharpness('auto', { ratio: 2, memory: 8 });
  assert.equal(s.rest(true), false, 'nothing was given up');
  s.rest(false);
  // Hardly moves at all: two steps at once.
  assert.equal(play(s, 25, 90), 1);
  assert.equal(s.ratio, 1.1);
  assert.equal(s.rest(true), true);
  assert.equal(s.ratio, 2);
  assert.equal(s.rest(false), true);
  assert.equal(s.ratio, 1.1);
  play(s, 200, 90);
  assert.equal(s.ratio, 0.8);
});

test('a GPU that is seconds behind is not a pause', () => {
  const s = new Sharpness('auto', { ratio: 2, memory: 8 });
  const at = [0, 900, 1800, 2700];
  assert.deepEqual(at.map((t) => s.frame(t, 5, true, t > 0)), [false, false, true, false]);
  assert.equal(s.ratio, 0.8);
  assert.equal(s.rest(true), true);
  assert.equal(s.ratio, 2);
});

test('sharpness does not react to a busy processor, to pauses, or when it must not', () => {
  const s = new Sharpness('auto', { ratio: 2, memory: 8 });
  assert.equal(play(s, 300, 50, 40), 0);
  assert.equal(play(s, 300, 1000), 0);
  assert.equal(play(new Sharpness('high', { ratio: 2, memory: 8 }), 300, 60), 0);
  const low = new Sharpness('low', { ratio: 3, memory: 8 });
  assert.deepEqual([low.ratio, low.samples, low.budget], [1, 1, 96 * 2 ** 20]);
});

const json = (value, init) => new Response(JSON.stringify(value), init);

test('the client asks only its own server and names everything as the API does', async () => {
  const seen = [];
  const api = createClient({
    baseUrl: 'http://maps.local/',
    apiKey: 'k',
    fetch: async (url, o) => (seen.push([o.method, url, o.body && JSON.parse(o.body), o.headers.authorization]), json({ hits: [{ id: '1' }], heights: [1, null], routes: [] })),
  });
  assert.deepEqual(await api.search({ q: 'Абай 1', near: [71, 51], bbox: [1, 2, 3, 4], limit: 5 }), [{ id: '1' }]);
  await api.reverse({ at: [71, 51], lang: 'kk' });
  await api.feature({ dataset: 'a/b', id: '7' });
  assert.deepEqual(await api.elevation({ points: [[71, 51], [0, 0]] }), [1, null]);
  await api.route({ profile: 'truck', points: [[71, 51], [72, 51]], vehicle: { height: 4, weight: 20, hazmat: true }, dataset: 'kz' });
  await api.datasets();
  assert.ok(seen.every((s) => s[1].startsWith('http://maps.local/api/v1/') && s[3] === 'Bearer k'));
  const q = new URL(seen[0][1]).searchParams;
  assert.deepEqual(Object.fromEntries(q), { q: 'Абай 1', lon: '71', lat: '51', bbox: '1,2,3,4', limit: '5' });
  assert.ok(seen[2][1].endsWith('/features/a%2Fb/7'));
  assert.deepEqual(seen[4].slice(0, 3), ['POST', 'http://maps.local/api/v1/route?dataset=kz', { profile: 'truck', points: [[71, 51], [72, 51]], vehicle: { height: 4, weight: 20, hazmat: true } }]);
});

test('errors of the client have a code', async () => {
  const client = (answer, more) => createClient({ baseUrl: '', fetch: answer, ...more });
  const code = (c, more = {}) => (e) => e instanceof MapsApiError && Object.entries({ code: c, ...more }).every(([k, v]) => e[k] === v);
  const limited = json({ error: { code: 'rate_limited', message: 'Slow down' } }, { status: 429, headers: { 'retry-after': '7', 'x-request-id': 'r1' } });
  await assert.rejects(client(async () => limited).datasets(), code('rate_limited', { status: 429, retryAfter: 7, requestId: 'r1', message: 'Slow down' }));
  await assert.rejects(client(async () => new Response('<html>', { status: 502 })).datasets(), code('bad_response', { status: 502 }));
  await assert.rejects(client(async () => json({}, { status: 500 })).datasets(), code('bad_response', { status: 500 }));
  await assert.rejects(client(async () => { throw new TypeError('x'); }).datasets(), code('network', { status: 0 }));
  const hang = (_, o) => new Promise((_, no) => o.signal.addEventListener('abort', () => no(o.signal.reason)));
  await assert.rejects(client(hang, { timeout: 10 }).datasets(), code('timeout'));
  const stop = new AbortController();
  const p = client(hang).datasets({ signal: stop.signal });
  stop.abort();
  await assert.rejects(p, { name: 'AbortError' });
  await assert.rejects(client(hang).datasets({ signal: stop.signal }), { name: 'AbortError' });
});

test('the Sun is where JPL Horizons sees it', () => {
  const known = JSON.parse(readFileSync(new URL('../../../crates/mapengine/tests/data/sun.json', import.meta.url), 'utf8'));
  assert.ok(known.length >= 20);
  for (const [time, lng, lat, azimuth, elevation] of known) {
    const s = sunAt(new Date(time));
    const off = Math.abs(((s.azimuth([lng, lat]) - azimuth + 540) % 360) - 180) * Math.cos((elevation * Math.PI) / 180);
    assert.ok(Math.abs(s.elevation([lng, lat]) - elevation) < 0.05 && off < 0.05, `${time} at ${lng} ${lat}: ${s.elevation([lng, lat])}, ${s.azimuth([lng, lat])}`);
    assert.ok(Math.abs(s.elevation(s.subsolar) - 90) < 1e-4);
  }
  for (const bad of [new Date(NaN), new Date('1850-01-01'), 5]) assert.throws(() => sunAt(bad), TypeError);
});

test('a wrong atmosphere changes nothing', () => {
  const off = { stars: false, haze: false, sun: 'off', shadows: false };
  assert.deepEqual(nextAtmosphere(off, { haze: true }), { ...off, haze: true });
  const at = new Date('2026-12-25T06:00Z');
  const next = nextAtmosphere(off, { sun: at });
  at.setTime(0);
  assert.equal(next.sun.toISOString(), '2026-12-25T06:00:00.000Z', 'its own date');
  for (const bad of [{ sun: 'noon' }, { sun: new Date(NaN) }, { stars: 1 }, { shadows: 'yes' }]) assert.throws(() => nextAtmosphere(off, bad), TypeError);
});

test('buildings: heights and ids are checked before anything changes', () => {
  assert.equal(flattenColors(null), null);
  const c = flattenColors({ steps: [{ from: 0, color: '#123' }, { from: 9.5, color: '#ff8000' }], unknown: '#808080' });
  assert.deepEqual([[...c.from], [...c.colors], c.unknown], [[0, 95], [0x112233, 0xff8000], 0x808080]);
  const step = (from, color = '#fff') => ({ from, color });
  for (const steps of [[], [step(-1)], [step(NaN)], [step(5), step(5)], [step(0, 'red')], [step(0, '#ffffff80')], Array.from({ length: 17 }, (_, i) => step(i))])
    assert.throws(() => flattenColors({ steps, unknown: '#808080' }), TypeError);
  assert.deepEqual(checkSelected(['w1', 'o4611686018427387903', 'w1']), ['w1', 'o4611686018427387903']);
  for (const bad of ['w1', [1], ['x1'], ['w'], ['w1 '], ['o4611686018427387904'], Array(1001).fill('w1')]) assert.throws(() => checkSelected(bad), TypeError);
});

test('another body: frames of tiles and pictures', async () => {
  const { checkLayer, frameQuery, pushBody, heightZooms, pushHeights, sameFiles } = await import('../dist/planet.js');
  assert.deepEqual([3, 32 + 3, 128 + 3, 256 + 64 + 3].map(frameQuery), ['', '', '?frame=north', '?frame=south']);

  const calls = [];
  const engine = new Proxy({}, { get: (_, name) => (...a) => calls.push([name, ...a]) });
  const moon = { id: 'moon', version: '1', bbox: [-180, -90, 180, 90], min_zoom: 0, max_zoom: 12 };
  pushBody(engine, moon);
  assert.deepEqual(calls, [], 'the Earth is told nothing');
  const body = { ...moon, body: { id: 'moon', radius: 1737400 }, frames: ['main', 'north', 'south'], terrain: { max_zoom: 7, bbox: moon.bbox, frames: ['main', 'south'] } };
  pushBody(engine, body);
  pushHeights(engine, body);
  assert.deepEqual(calls, [['set_body', 1737400], ['add_frame', 1, 12], ['add_frame', 2, 12], ['add_terrain_frame', 2, 7]]);
  calls.length = 0;
  const deep = { ...body, terrain: { ...body.terrain, max_zoom: 5, frames: ['main', 'north', 'south'], max_zooms: { main: 5, south: 8 } } };
  pushHeights(engine, deep);
  assert.deepEqual(calls, [['add_terrain_frame', 1, 5], ['add_terrain_frame', 2, 8]]);
  assert.deepEqual([heightZooms(deep), heightZooms(body), heightZooms({ ...moon, terrain: null })], [[5, 5, 8], [7, 7, 7], [0, 0, 0]]);
  assert.throws(() => pushBody(engine, { ...body, body: { id: 'moon', radius: NaN } }), TypeError);

  const layer = { url: (f, z, x, y) => `/l/${f}/${z}/${x}/${y}`, frames: { main: { min_zoom: 0, max_zoom: 6 }, south: { min_zoom: 1, max_zoom: 5 } } };
  const base = 'https://maps.example/';
  const flat = checkLayer(layer, base, base);
  assert.deepEqual([...flat.zooms], [0, 6, -1, -1, 1, 5]);
  assert.equal(flat.url(256 + 4, 3, 2), 'https://maps.example/l/south/4/3/2');
  assert.ok(sameFiles(flat, checkLayer({ ...layer, opacity: 0.5 }, base, base)));
  assert.ok(!sameFiles(flat, checkLayer({ ...layer, url: (f, z, x, y) => `/m/${f}/${z}/${x}/${y}` }, base, base)));
  assert.throws(() => checkLayer({ ...layer, frames: {} }, base, base), TypeError);
  assert.throws(() => checkLayer({ ...layer, url: () => 'https://other.example/x' }, base, base), TypeError);
});
