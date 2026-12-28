import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkEvents, checkMoment, pushEvents, pushMoment } from '../dist/moments.js';
import { isThematic } from '../dist/thematic.js';

const DAY = 86_400_000;
const T = Date.UTC(2026, 10, 26);
const events = { type: 'events', color: '#f00', coordinates: [[70, 50], [-170, -20], [10, 5]], times: [T + 30 * DAY, T, T + 1500] };

test('events keep their seconds although the engine has 32 bits for them', () => {
  assert.ok(isThematic(events));
  const f = checkEvents({ ...events, widths: [4, 8, 12], waves: [0, 30, 0], colors: ['#fff', '#000', '#f00'] });
  assert.equal(f.from, T);
  assert.deepEqual([...f.times], [30 * 86_400, 0, 1.5]);
  assert.deepEqual([...f.widths], [4, 8, 12]);
  assert.deepEqual([...f.colors.slice(0, 8)], [255, 255, 255, 255, 0, 0, 0, 255]);
  const d = checkEvents(events);
  assert.deepEqual([[...d.widths], [...d.waves]], [[6, 6, 6], [0, 0, 0]]);
  assert.equal(checkEvents({ ...events, coordinates: [], times: [] }).from, 0);
});

test('a moment is told in the seconds of its events', () => {
  const calls = [];
  const engine = { set_moments: (...a) => calls.push(['set', a[0], a[1].length]), show_moment: (...a) => calls.push(['show', ...a]) };
  const f = checkEvents(events);
  pushEvents(engine, 'a', f);
  pushMoment(engine, 'a', f, checkMoment(T + DAY, { flare: 60_000, rest: 0.5 }));
  assert.deepEqual(calls, [['set', 'a', 6], ['show', 'a', 86_400, 60, 0.5]]);
  assert.deepEqual(checkMoment(0), { at: 0, flare: 3_600_000, rest: 0.55 });
});

test('wrong events and moments are errors', () => {
  for (const o of [{ times: [1] }, { times: undefined }, { times: [1, 2, NaN] }, { times: [1, 2, 1e18] }, { widths: [1] }, { waves: [1, 2, -3] }, { colors: ['x', '#fff', '#fff'] }, { width: 999 }, { coordinates: [[0, 0], [0, 99], [1, 1]] }, { coordinates: Array(200_001).fill([0, 0]) }])
    assert.throws(() => checkEvents({ ...events, ...o }), TypeError, JSON.stringify(o).slice(0, 60));
  for (const [at, o] of [[NaN], ['1'], [0, { flare: 0 }], [0, { rest: 2 }]]) assert.throws(() => checkMoment(at, o), TypeError);
});
