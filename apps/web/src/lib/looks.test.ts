import { expect, it } from 'vitest';
import { looksHome, type Region, type WorldInfo } from './world';


const info = { members: [{ id: 'kazakhstan', countries: ['KZ'] }, { id: 'france', countries: ['FR'] }] } as unknown as WorldInfo;
const at = (dataset: string | null, country: Region['country'] = { ru: 'Страна' }): Region => ({ dataset, names: null, country, routing: true });

it('knows when the map looks at the country with statistics of its own', () => {
  expect(looksHome(6, at('kazakhstan', null), info)).toBe(true);
  expect(looksHome(6, at('france'), info)).toBe(false);
  // Not installed, but known by the overview.
  expect(looksHome(6, at(null), info)).toBe(false);
  // The whole world is in view, whatever is in the middle.
  expect(looksHome(2, at('kazakhstan'), info)).toBe(false);
  // The sea and an answer that has not come change nothing.
  expect(looksHome(6, at(null, null), info)).toBeNull();
  expect(looksHome(6, null, info)).toBeNull();
});
