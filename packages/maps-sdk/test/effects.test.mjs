import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkFlows } from '../dist/flows.js';
import { checkHeat } from '../dist/heat.js';
import { checkHexes, isCell } from '../dist/hexes.js';
import { checkWind, readField, windOf } from '../dist/wind.js';

/** `JFL1` as docs/API.md describes it. */
function file({ planes = 2, bounds = [46, 40, 88, 56], columns = 3, rows = 2, unit = 0.1, values } = {}) {
  const all = values ?? Array.from({ length: planes * columns * rows }, (_, i) => i - 3);
  const v = new DataView(new ArrayBuffer(48 + all.length * 2));
  [...'JFL1'].forEach((c, i) => v.setUint8(i, c.charCodeAt(0)));
  v.setUint8(4, planes);
  bounds.forEach((b, i) => v.setFloat64(8 + i * 8, b, true));
  v.setUint16(40, columns, true);
  v.setUint16(42, rows, true);
  v.setFloat32(44, unit, true);
  all.forEach((x, i) => v.setInt16(48 + i * 2, x, true));
  return v.buffer;
}

test('a field of numbers is read as the server wrote it', () => {
  const f = readField(file({ values: [-120, 0, 5, -32768, 32767, 1, 7, 7, 7, 7, 7, 7] }));
  assert.deepEqual(f.bounds, [46, 40, 88, 56]);
  assert.deepEqual([f.columns, f.rows, f.planes.length], [3, 2, 2]);
  assert.deepEqual([...f.planes[0]], [-12, 0, 0.5, NaN, 3276.7, 0.1].map(Math.fround));
  const w = windOf(f);
  assert.equal(w.north, f.planes[1]);
  assert.throws(() => windOf(readField(file({ planes: 1 }))), TypeError);
});

test('a damaged field is refused', () => {
  const good = file();
  assert.throws(() => readField(good.slice(0, 20)), TypeError);
  assert.throws(() => readField(good.slice(0, -1)), TypeError);
  assert.throws(() => readField(new ArrayBuffer(0)), TypeError);
  const other = good.slice(0);
  new Uint8Array(other)[3] = 50;
  assert.throws(() => readField(other), TypeError);
  for (const more of [{ bounds: [88, 40, 46, 56] }, { bounds: [NaN, 40, 88, 56] }, { columns: 1, rows: 6 }, { planes: 0, values: [] }, { unit: NaN }, { unit: 0 }, { unit: -1 }]) {
    assert.throws(() => readField(file(more)), TypeError, JSON.stringify(more));
  }
  // Sizes that promise more than there is.
  assert.throws(() => readField(file({ columns: 65535, rows: 65535, values: [1, 2] })), TypeError);
});

test('a field of wind is copied and checked', () => {
  const f = windOf(readField(file()));
  const w = checkWind(f);
  f.east[0] = 99;
  assert.notEqual(w.east[0], 99);
  assert.deepEqual([w.color.length, w.density, w.ms], [0, 1, 800]);
  assert.equal(checkWind(f, { color: '#fff', density: 3, ms: 0 }).color.length, 4);
  for (const o of [{ color: 'red' }, { density: 0 }, { density: NaN }, { density: 1e9 }, { ms: -1 }, { ms: Infinity }]) assert.throws(() => checkWind(f, o), TypeError, JSON.stringify(o));
  for (const o of [{ columns: 1e9 }, { columns: 2.5 }, { rows: 3 }, { east: [1, 2, 3, 4, 5, 6] }, { north: new Float32Array(5) }, { bounds: [1, 2, 3] }, { bounds: [0, 0, 400, 10] }]) {
    assert.throws(() => checkWind({ ...f, ...o }), TypeError, JSON.stringify(o));
  }
});

test('indexes of H3 are told from other texts', () => {
  for (const c of ['8720e6000ffffff', '821c07fffffffff', '8a1c00000007fff', '8001fffffffffff', '80f3fffffffffff', '8720E6000FFFFFF', '08720e6000ffffff']) assert.ok(isCell(c), c);
  for (const c of [
    '', ' ', '8720e6000fffff', '8720e6000fffffff', '7720e6000ffffff', '8720e6000fffffe', '8720e600fffffff', '80f5fffffffffff', 'ffffffffffffffff',
    // Digit 1 of a pentagon does not exist; an edge, not a cell.
    '81087ffffffffff', '115283473fffffff', '8720e6000ffffff ', 'x720e6000ffffff', '\u0668720e6000fffff',
  ]) assert.ok(!isCell(c), c);
});

const hexes = { type: 'hexes', color: '#fff', cells: ['8720e6000ffffff', '8720e6001ffffff'], colors: ['#ff0000', '#00ff0080'] };

test('cells', () => {
  const f = checkHexes({ ...hexes, opacity: 0.5, heights: [0, 1000], outline: { color: '#000', width: 1 } });
  assert.equal(f.cells, '8720e6000ffffff 8720e6001ffffff');
  assert.deepEqual([...f.colors], [255, 0, 0, 128, 0, 255, 0, 64]);
  assert.deepEqual([...f.heights], [0, 1000]);
  assert.equal(f.outlineColor.length, 4);
  assert.deepEqual([checkHexes(hexes).heights.length, checkHexes(hexes).outlineColor.length], [0, 0]);
  const many = (n) => ({ ...hexes, cells: Array(n).fill(hexes.cells[0]), colors: Array(n).fill('#123456') });
  assert.equal(checkHexes(many(20_000)).colors.length, 80_000);
  assert.throws(() => checkHexes(many(20_001)), TypeError);
  for (const o of [{ cells: ['8720e6000ffffff', 'no'] }, { cells: ['8720e6000ffffff', null] }, { colors: ['#fff'] }, { colors: undefined }, { heights: [1] }, { heights: [1, NaN] }, { heights: [1, -5] }, { heights: [1, Infinity] }, { order: NaN }]) {
    assert.throws(() => checkHexes({ ...hexes, ...o }), TypeError, JSON.stringify(o));
  }
});

const flows = { type: 'flows', color: '#0af', coordinates: [[[70, 50], [71, 51]], [[0, 0], [10, 0], [20, 5]]] };

test('flows', () => {
  const f = checkFlows({ ...flows, widths: [1, 8], speeds: [0, 90] });
  assert.deepEqual([...f.ends], [2, 5]);
  assert.deepEqual([...f.coords.slice(0, 4)], [70, 50, 71, 51]);
  assert.deepEqual([...f.speeds], [0, 90]);
  const d = checkFlows({ ...flows, speed: 7 });
  assert.deepEqual([[...d.widths], [...d.speeds], d.arc, d.height], [[3, 3], [7, 7], false, 0.2]);
  assert.throws(() => checkFlows({ ...flows, coordinates: Array(10_001).fill([]) }), TypeError);
  assert.throws(() => checkFlows({ ...flows, coordinates: [Array(200_001).fill([0, 0])] }), TypeError);
  for (const o of [{ color: '' }, { widths: [1] }, { widths: [1, 65] }, { speeds: [1, NaN] }, { speed: -1 }, { height: 2 }, { colors: ['#fff'] }, { coordinates: [[[NaN, 0]]] }, { coordinates: [[[1, 95]]] }, { coordinates: [[[1e9, 5]]] }]) {
    assert.throws(() => checkFlows({ ...flows, ...o }), TypeError, JSON.stringify(o));
  }
});

test('heat', () => {
  const heat = { type: 'heat', coordinates: [[70, 50], [71, 51]], ramp: ['#000', '#fff'] };
  const f = checkHeat({ ...heat, weights: [0, 5], opacity: 0.5 });
  assert.deepEqual([...f.ramp], [0, 0, 0, 0.5, 1, 1, 1, 0.5]);
  assert.deepEqual([f.radius, [...f.weights]], [30, [0, 5]]);
  const c = checkHeat({ type: 'heat', ramp: heat.ramp, cells: hexes.cells, weights: [1, 2] });
  assert.deepEqual([c.cells, c.coords.length, c.weights.length], ['8720e6000ffffff 8720e6001ffffff', 0, 2]);
  assert.throws(() => checkHeat({ ...heat, coordinates: Array(200_001).fill([0, 0]) }), TypeError);
  for (const o of [{ cells: hexes.cells }, { coordinates: undefined }, { coordinates: undefined, cells: ['x'] }, { ramp: ['#000'] }, { ramp: Array(17).fill('#000') }, { ramp: undefined }, { weights: [1] }, { weights: [1, -1] }, { weights: [1, NaN] }, { radius: 0 }, { radius: 513 }, { coordinates: [[0, undefined]] }]) {
    assert.throws(() => checkHeat({ ...heat, ...o }), TypeError, JSON.stringify(o));
  }
});
