import { expect, it } from 'vitest';
import { earthAt } from './earth';

it('shows the whole Earth at the same part of every window', () => {
  expect(earthAt(959)).toEqual({ center: [74.289, 29.488], zoom: 2.51, bearing: 0, pitch: 0 });
  expect(earthAt(959 / 2).zoom).toBeCloseTo(1.51);
  expect(earthAt(0).zoom).toBe(0);
});
