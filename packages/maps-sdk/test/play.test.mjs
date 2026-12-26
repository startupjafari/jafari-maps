import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { moment } from '../dist/atmosphere.js';
import { Player, checkShots, soft } from '../dist/play.js';
import { SLOPE_CLASSES } from '../dist/slopes.js';

/** An engine that only remembers, and a clock moved by hand. */
function stage({ reduced = false, sun = null } = {}) {
  const s = { guided: false, moving: false, pose: [10, 20, 3, 0, 0], frames: 0, stops: 0, wakes: 0, day: sun, suns: [] };
  const engine = {
    travel(from, to, k) {
      s.guided = s.moving = true;
      s.frames++;
      s.pose = [...from].map((v, i) => v + (to[i] - v) * k);
    },
    travel_time: () => 1000,
    rest: () => void (s.moving = false),
    guided: () => s.guided,
    stop: () => ((s.guided = s.moving = false), s.stops++),
  };
  return Object.assign(s, {
    engine: () => engine,
    camera: () => ({ center: s.pose.slice(0, 2), zoom: s.pose[2], bearing: s.pose[3], pitch: s.pose[4] }),
    reduced: () => reduced,
    sun: () => s.day,
    shine: (at) => (s.suns.push((s.day = at).getTime())),
    wake: () => s.wakes++,
  });
}
const play = (s, shots, o = {}) => new Player(checkShots(shots, o, moment), o, { ...Object.fromEntries(['engine', 'camera', 'reduced', 'sun', 'shine', 'wake'].map((k) => [k, s[k]])) });
/** Steps of 16 ms from `now` for `ms`. */
const run = (p, now, ms) => {
  for (let t = 0; t <= ms; t += 16) p.step(now + t);
  return now + ms;
};
const how = (p) => Promise.race([p.done, new Promise((r) => setTimeout(r, 5, 'goes on'))]);

test('one shot after another, what is left out stays', async () => {
  const s = stage();
  const seen = [];
  const p = play(s, [{ center: [70, 50], zoom: 10, ms: 400 }, { pitch: 60, hold: 0 }, { bearing: 90, ms: 0 }], { onShot: (i) => seen.push(i) });
  assert.deepEqual(s.pose, [10, 20, 3, 0, 0]);
  let now = run(p, 1000, 200);
  assert.ok(s.pose[2] > 5 && s.pose[2] < 8, String(s.pose));
  now = run(p, now, 260);
  assert.deepEqual(s.pose.slice(0, 3), [70, 50, 10]);
  now = run(p, now, 1300);
  assert.deepEqual(s.pose, [70, 50, 10, 90, 60]);
  assert.deepEqual(seen, [0, 1, 2]);
  assert.equal(await how(p), 'finished');
  assert.equal(s.stops, 1);
});

test('a map that sleeps when nothing moves is woken between two shots', async () => {
  const s = stage();
  const p = play(s, [{ zoom: 5, ms: 100 }, { zoom: 8, ms: 100 }]);
  let [now, wakes] = [0, 0];
  // As the map does it: another frame only while the engine moves or somebody has asked for it.
  while (now < 1000 && (s.moving || s.wakes > wakes)) {
    wakes = s.wakes;
    p.step((now += 16));
  }
  assert.equal(await how(p), 'finished');
  assert.equal(s.pose[2], 8);
});

test('while the camera stands nothing is drawn, an orbit turns', async () => {
  const s = stage();
  const p = play(s, [{ ms: 0, hold: 2000 }, { orbit: 180, hold: 1000 }, { zoom: 5, ms: 0 }]);
  p.step(0);
  const drawn = s.frames;
  assert.equal(s.moving, false);
  p.step(500);
  p.step(1500);
  assert.equal(s.frames, drawn);
  p.step(2001);
  let now = run(p, 2016, 500);
  assert.ok(s.moving && s.pose[3] > 60 && s.pose[3] < 120, String(s.pose));
  now = run(p, now, 600);
  assert.equal(s.pose[3], 180);
  assert.equal(s.pose[2], 5);
  assert.equal(await how(p), 'finished');
});

test('a gesture ends it and keeps the camera', async () => {
  for (const rests of [false, true]) {
    const s = stage();
    const p = play(s, [rests ? { ms: 0, hold: 1000 } : { zoom: 9, ms: 1000 }]);
    run(p, 0, 200);
    s.guided = false;
    p.step(220);
    assert.equal(await how(p), 'stopped');
    assert.equal(s.stops, 0);
    const { frames } = s;
    run(p, 300, 2000);
    p.pause(true);
    p.stop();
    assert.equal(s.frames, frames);
  }
});

test('a pause stops the clock, also when it began between two frames', async () => {
  const s = stage();
  const p = play(s, [{ zoom: 13, ms: 1000 }]);
  run(p, 0, 480);
  const { pose } = s;
  p.pause(true);
  assert.equal(s.moving, false);
  run(p, 500, 5000);
  assert.deepEqual(s.pose, pose);
  p.pause(false);
  p.step(9000);
  assert.deepEqual(s.pose, pose);
  // A tab that was hidden goes on where it was, not at the end.
  p.step(99_000);
  assert.ok(s.pose[2] < 13);
  run(p, 99_000, 600);
  assert.equal(await how(p), 'finished');
});

test('a loop comes back to the first shot and ends by `stop`', async () => {
  const s = stage();
  const seen = [];
  const p = play(s, [{ zoom: 4, ms: 100 }, { zoom: 6, ms: 100 }], { loop: true, onShot: (i) => seen.push(i) });
  run(p, 0, 700);
  assert.deepEqual(seen.slice(0, 5), [0, 1, 0, 1, 0]);
  p.stop();
  assert.equal(await how(p), 'stopped');
  assert.equal(s.stops, 1);
});

test('with reduced motion places change without a flight', async () => {
  const s = stage({ reduced: true });
  const p = play(s, [{ zoom: 8, ms: 3000, orbit: 360 }, { zoom: 9 }]);
  p.step(0);
  assert.deepEqual([s.pose[2], s.pose[3], s.moving], [8, 0, false]);
  // 360 degrees at 80 ms.
  p.step(28_000);
  assert.equal(s.pose[2], 8);
  p.step(28_801);
  p.step(28_817);
  assert.equal(s.pose[2], 9);
  assert.equal(await how(p), 'finished');
});

test('the Sun moves within a day and jumps to another one', () => {
  const at = (h) => new Date(Date.UTC(2026, 5, 21, h));
  const s = stage({ sun: at(3) });
  const p = play(s, [{ sun: at(9), ms: 1000 }, { sun: new Date(Date.UTC(2026, 11, 21)), ms: 1000 }]);
  let now = run(p, 0, 500);
  assert.ok(s.day > at(5) && s.day < at(7), String(s.day));
  assert.ok(s.suns.every((t, i) => !i || t >= s.suns[i - 1]));
  now = run(p, now, 520);
  assert.equal(s.day.getTime(), Date.UTC(2026, 11, 21));
});

test('a lost graphics device does not end it', async () => {
  const s = stage();
  const p = play(s, [{ zoom: 13, ms: 1000 }]);
  run(p, 0, 480);
  s.guided = false;
  p.resume(s.engine());
  p.step(700);
  assert.equal(await how(p), 'goes on');
  p.stop();
});

test('wrong shots are refused before anything moves', () => {
  const bad = [{ zoom: NaN }, { zoom: 23 }, { ms: -1 }, { ms: Infinity }, { hold: 1e9 }, { orbit: '90' }, { center: [1] }, { center: [0, 91] }, { center: 'here' }, { sun: new Date(NaN) }, { sun: 5 }, { pitch: -1 }];
  for (const b of bad) assert.throws(() => checkShots([{ zoom: 3 }, b], {}, moment), TypeError, JSON.stringify(b));
  for (const l of [[], null, Array(1001).fill({})]) assert.throws(() => checkShots(l, {}, moment), TypeError);
  assert.throws(() => checkShots([{}], { onShot: 1 }, moment), TypeError);
  const own = { center: [1, 2], sun: new Date(Date.UTC(2026, 0)) };
  const [copy] = checkShots([own], {}, moment);
  own.center[0] = 99;
  own.sun.setFullYear(1990);
  assert.deepEqual([copy.center[0], copy.sun.getUTCFullYear()], [1, 2026]);
});

test('an orbit sets off and arrives softly', () => {
  const all = Array.from({ length: 101 }, (_, i) => soft(i / 100));
  assert.deepEqual([all[0], all[100]], [0, 1]);
  assert.ok(all.every((v, i) => !i || (v >= all[i - 1] && v - all[i - 1] < 0.0125)));
  assert.ok(Math.abs(soft(0.5) - 0.5) < 1e-9 && all[1] < 0.001);
});

test('the legend of slopes has the colours of the map', () => {
  const wgsl = readFileSync(new URL('../../../crates/mapengine/src/shaders/relief.wgsl', import.meta.url), 'utf8');
  const from = /STEEP = array<f32, 5>\(([^)]+)\)/.exec(wgsl)[1].split(',').map(Number);
  const inks = [.../STEEP_INK = array<vec3f, 10>\(([\s\S]+?)\);/.exec(wgsl)[1].matchAll(/vec3f\(([^)]+)\)/g)].map((m) => `#${m[1].split(',').map((v) => Number(v).toString(16).padStart(2, '0')).join('')}`);
  for (const [i, theme] of ['dark', 'light'].entries()) {
    assert.deepEqual(SLOPE_CLASSES[theme].map((c) => c.from), from);
    assert.deepEqual(SLOPE_CLASSES[theme].map((c) => c.color), inks.slice(i * 5, i * 5 + 5));
  }
});

test('a pause goes by the clock of whoever leads the show', async () => {
  const s = stage();
  let now = 50_000;
  const o = {};
  const p = new Player(checkShots([{ ms: 0, hold: 1000 }, { zoom: 9, ms: 0 }], o, moment), o, { ...Object.fromEntries(['engine', 'camera', 'reduced', 'sun', 'shine', 'wake'].map((k) => [k, s[k]])), now: () => now });
  p.step(now);
  // 600 ms of a film have passed, whatever the computer needed for them.
  now += 600;
  p.pause(true);
  now += 90_000;
  p.pause(false);
  p.step(now);
  p.step(now + 300);
  assert.equal(s.pose[2], 3);
  p.step(now + 420);
  p.step(now + 436);
  assert.equal(s.pose[2], 9);
  assert.equal(await how(p), 'finished');
});
