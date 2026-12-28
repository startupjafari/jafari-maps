import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkNeighbour, hit, spotOf } from '../dist/neighbour.js';
import { along } from '../dist/gestures.js';
import { Crossing } from '../dist/passage.js';

test('the neighbour is another world at a known time', () => {
  assert.deepEqual(checkNeighbour({ id: 'moon', time: 5, padding: { right: 7 } }, 'earth'), { id: 'moon', time: 5, padding: { top: 0, right: 7, bottom: 0, left: 0 } });
  assert.ok(Math.abs(checkNeighbour({ id: 'earth' }, 'moon').time - Date.now()) < 1000);
  for (const n of [{ id: 'earth' }, { id: 'mars' }, { id: 'moon', time: new Date(NaN) }, { id: 'moon', padding: { top: NaN } }]) assert.throws(() => checkNeighbour(n, 'earth'), TypeError);
});

test('a finger needs less aim than there is to see, but the globe lies before the ball', () => {
  const s = spotOf([100, 100, 10, 0, 1]);
  assert.deepEqual(s, { id: 'moon', x: 100, y: 100, radius: 10, toScale: false });
  assert.equal(spotOf([]), null);
  assert.ok(hit(s, [121, 100], false, []) && !hit(s, [123, 100], false, []));
  assert.ok(hit({ ...s, radius: 40 }, [147, 100], true, []) && !hit({ ...s, radius: 40 }, [147, 100], false, []));
  assert.ok(!hit(s, [100, 100], false, [100, 100, 50]) && hit({ ...s, toScale: true }, [100, 100], false, [100, 100, 50]));
  assert.ok(!hit(null, [0, 0], false, []));
});

/** Two maps that only remember. */
function stage({ still = false, loaded = true, portrait = 'none', begun = true } = {}) {
  const s = { parts: [], dressed: [], veils: [], left: 0, loaded, now: 0, globe: [10, 20, 30, 0.2, 1, 2, 3, 0] };
  const from = [1, 2, 3, 4, 5];
  const engine = {
    passage_depth: () => 0,
    passage: (a, to, k) => (assert.deepEqual([...a], from), s.parts.push(k), (s.to = [...to])),
    rest() {},
    leave_passage: () => s.left++,
    show_arrival: (k) => s.dressed.push(k),
  };
  s.way = new Crossing(
    { engine: () => engine, wake() {}, from, guess: s.globe.map((v) => v + 1), still },
    { engine: () => ({ globe: () => Float64Array.from(s.globe), tile_count: () => 0 }), begun: () => begun, loaded: () => s.loaded, portrait: () => portrait, calm() {}, veil: (v) => s.veils.push(v) },
  );
  void s.way.end.then((e) => (s.end = e));
  s.run = async (ms) => {
    for (const to = s.now + ms; s.now < to;) s.way.step((s.now += 16));
    await null;
  };
  return s;
}

test('the way goes on, waits, and then the other map comes out', async () => {
  const s = stage({ loaded: false });
  await s.run(3000);
  assert.ok(s.parts.every((k, i) => i === 0 || k >= s.parts[i - 1]) && s.parts.at(-1) === 1);
  assert.deepEqual(s.to, s.globe, 'it has learnt where the other globe is');
  const n = s.parts.length;
  await s.run(1000);
  assert.deepEqual([s.parts.length, s.veils, s.end], [n, [], undefined]);
  s.loaded = true;
  await s.run(500);
  assert.deepEqual([s.veils.at(-1), s.end, s.left], [1, 'there', 0]);
  s.way.back();
  s.way.stop();
  await s.run(100);
  assert.deepEqual([s.end, s.left], ['there', 0]);
});

test('it goes back from every moment, at once when the camera is taken', async () => {
  for (const at of [100, 1200, 2600]) {
    const s = stage();
    await s.run(at);
    s.way.back();
    s.way.back();
    await s.run(3500);
    assert.deepEqual([s.end, s.left, s.parts.at(-1)], ['back', 1, 0]);
    assert.ok(!s.veils.length || s.veils.at(-1) === 0);
  }
  const s = stage();
  await s.run(500);
  s.way.stop();
  await s.run(16);
  assert.deepEqual([s.end, s.left], ['back', 1]);
});

test('a long frame moves nothing far, and a world that never comes is a failure', async () => {
  const s = stage({ loaded: false });
  s.way.step(0);
  s.way.step(3000);
  assert.ok(s.parts.at(-1) < 0.01);
  s.now = 3000;
  await s.run(36_000);
  assert.deepEqual([s.end, s.left], ['failed', 1]);
});

test('the ball looks like the other globe before that comes out; the way waits for an engine that starts', async () => {
  const s = stage({ portrait: 'there' });
  await s.run(2800);
  assert.ok(s.dressed.at(-1) === 1 && s.veils.length === 0);
  await s.run(700);
  assert.deepEqual([s.veils.at(-1), s.end], [1, 'there']);
  const late = stage({ begun: false });
  await late.run(1000);
  assert.equal(late.parts.length, 0);
  await late.run(600);
  assert.ok(late.parts.length > 0);
});

test('the map follows a pointer evenly between its events', () => {
  const path = [0, 8, 24].map((time) => ({ time, at: [time, 2 * time] }));
  assert.deepEqual(along([...path], -5), [0, 0]);
  assert.deepEqual([4, 16, 20].map((t) => along([...path], t)), [[4, 8], [16, 32], [20, 40]]);
  assert.deepEqual(along([...path], 90), [24, 48]);
});

test('without motion only the maps change', async () => {
  const s = stage({ still: true });
  await s.run(400);
  assert.deepEqual([s.parts, s.end, s.left], [[], 'there', 0]);
});
