import assert from 'node:assert/strict';
import { test } from 'node:test';
import { flatAircraft, flatSatellites, kindOf } from '../dist/flyers.js';

const iss = { key: 25544, epoch: 1.8e9, motion: 15.49, eccentricity: 0.0005, inclination: 51.6, node: 1, perigee: 2, anomaly: 3, drag: 1e-4, color: '#ff0000', large: true };

test('satellites become rows of ten numbers', () => {
  const f = flatSatellites([iss, { ...iss, key: 2, large: undefined, color: '#00ff0080' }]);
  assert.equal(f.numbers.length, 20);
  assert.deepEqual([f.numbers[0], f.numbers[9], f.numbers[10], f.numbers[19]], [25544, 1, 2, 0]);
  assert.deepEqual([...f.colors], [255, 0, 0, 255, 0, 255, 0, 128]);
});

test('one wrong row does not hide the rest', () => {
  assert.equal(flatSatellites([{ ...iss, motion: NaN }, iss, { ...iss, key: -1 }]).numbers.length, 10);
  const plane = { key: 1, time: 1, position: [8, 50], altitude: 1, speed: 1, course: 1, climb: 0, color: '#fff' };
  assert.equal(flatAircraft([plane, { ...plane, position: [NaN, 1] }]).numbers.length, 8);
  assert.throws(() => flatAircraft([{ ...plane, color: 'red' }]), TypeError);
});

test('kinds are the numbers of the engine', () => {
  assert.deepEqual([null, { kind: 'satellite', key: 1 }, { kind: 'aircraft', key: 1 }].map(kindOf), [255, 0, 1]);
});
