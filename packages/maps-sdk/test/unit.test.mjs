import assert from 'node:assert/strict';
import { test } from 'node:test';
import { BadTile, TileLoader } from '../dist/loader.js';
import { flatten, parseColor } from '../dist/overlay.js';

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
