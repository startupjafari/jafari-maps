import { expect, it } from 'vitest';
import { avoidable } from './store';

it('asks to avoid motorways only where there may be any', () => {
  expect(avoidable('bicycle', ['motorway', 'ferry'])).toEqual(['ferry']);
  expect(avoidable('foot', ['motorway'])).toEqual([]);
  expect(avoidable('car', ['motorway', 'unpaved'])).toEqual(['motorway', 'unpaved']);
  expect(avoidable('truck', ['motorway'])).toEqual(['motorway']);
});
