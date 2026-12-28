import assert from 'node:assert/strict';
import { test } from 'node:test';
import { BodySky, Flyover, flatPath } from '../dist/bodysky.js';

/** An engine that only remembers. */
function engine() {
  const calls = [];
  const s = { calls, guided: false };
  const e = new Proxy({}, {
    get: (_, name) => (...a) => {
      calls.push([name, ...a.map((v) => (v instanceof Float64Array ? [...v] : v))]);
      if (name === 'travel' || name === 'fly_over') s.guided = true;
      if (name === 'stop') s.guided = false;
      return { guided: s.guided, travel_time: 1000, flight_time: 10_000, flight_start: Float64Array.of(1, 2, 8, 90, 78) }[name];
    },
  });
  return Object.assign(s, { e, last: (name) => calls.findLast((c) => c[0] === name) });
}

const EARTH = { id: 'earth', subpoint: [1.4, 6], angularSize: 1.8, phase: 0.5 };

test('a new engine is told everything', () => {
  const sky = new BodySky('moon');
  sky.setSun({ subsolar: [-88, -1], time: new Date(1_577_793_600_000) });
  sky.setShadows(true);
  sky.setBody({ ...EARTH, distance: 4e8 });
  const s = engine();
  sky.push(s.e);
  assert.deepEqual(s.calls, [
    ['set_sun_vector', 'moon', -88, -1, 1_577_793_600],
    ['set_relief_shadows', true],
    ['set_body_in_sky', 'earth', 1.4, 6, 1.8, 0.5, 4e8],
  ]);
  const old = sky.ids();
  sky.setSun(null);
  sky.setBody(null);
  sky.pushSun(s.e);
  sky.pushBodies(s.e, old);
  assert.deepEqual(s.last('set_sun_vector'), ['set_sun_vector', 'moon', NaN, NaN, NaN]);
  assert.deepEqual(s.calls.at(-1), ['remove_body_in_sky', 'earth']);
});

test('a wrong value is an error and changes nothing', () => {
  const sky = new BodySky('moon');
  sky.setBody(EARTH);
  for (const b of [{ ...EARTH, phase: 2 }, { ...EARTH, subpoint: [0, 91] }, { ...EARTH, angularSize: NaN }, { ...EARTH, id: '' }, { ...EARTH, distance: 0 }]) assert.throws(() => sky.setBody(b), TypeError);
  assert.deepEqual(sky.ids(), ['earth']);
  assert.throws(() => sky.setSun({ subsolar: [0, 100] }), TypeError);
  assert.throws(() => sky.setSun({ subsolar: [0, 0], time: new Date(NaN) }), TypeError);
  assert.throws(() => sky.setShadows(1), TypeError);
  const p = { position: [0, 0], altitude: 100 };
  for (const path of [[], [p], [p, { ...p, altitude: 0 }], [p, { position: [0, NaN], altitude: 5 }], null]) assert.throws(() => flatPath(path), TypeError);
  assert.deepEqual([...flatPath([p, { position: [1, 2], altitude: 3 }])], [0, 0, 100, 1, 2, 3]);
});

const PATH = Float64Array.of(1, 2, 100, 3, 4, 100);
const fly = (s, reduced = false) => new Flyover(PATH, {
  engine: () => s.e, camera: () => ({ center: [0, 0], zoom: 2, bearing: 0, pitch: 0 }), reduced: () => reduced, sun: () => null, shine() {}, wake() {},
});
const run = (f, from, ms) => {
  for (let t = 0; t <= ms; t += 16) f.step(from + t);
  return from + ms;
};

test('it goes to the beginning, over the ground and ends', async () => {
  const s = engine();
  const f = fly(s);
  let now = run(f, 0, 900);
  assert.equal(s.last('fly_over'), undefined);
  assert.deepEqual(s.last('travel')[2], [1, 2, 8, 90, 78]);
  now = run(f, now, 5000);
  const k = s.last('fly_over')[2];
  assert.ok(k > 0.4 && k < 0.6, String(k));
  f.pause(true);
  now = run(f, now, 9000);
  assert.equal(s.last('fly_over')[2], k);
  f.pause(false);
  run(f, now, 7000);
  assert.equal(s.last('fly_over')[2], 1);
  assert.equal(await f.done, 'finished');
});

test('whoever does not like motion is there at once', async () => {
  const s = engine();
  const f = fly(s, true);
  f.step(0);
  assert.deepEqual(s.calls.filter((c) => c[0] === 'travel'), []);
  assert.equal(s.last('fly_over')[2], 1);
  assert.equal(await f.done, 'finished');
});

test('a gesture takes the camera, a new engine goes on', async () => {
  const s = engine();
  const f = fly(s);
  const now = run(f, 0, 5000);
  const k = s.last('fly_over')[2];
  const t = engine();
  s.e = t.e;
  f.resume(t.e);
  assert.equal(t.last('fly_over')[2], k);
  t.guided = false;
  f.step(now + 16);
  assert.equal(await f.done, 'stopped');
});
