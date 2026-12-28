import { expect, it } from 'vitest';
import { looksAt, type Region, type WorldInfo } from './world';


const info = { members: [{ id: 'kazakhstan', countries: ['KZ'] }, { id: 'france', countries: ['FR'] }] } as unknown as WorldInfo;
const at = (dataset: string | null, country: Region['country'] = { ru: 'Страна' }): Region => ({ dataset, names: null, country, routing: true });

it('knows which country the map looks at', () => {
  expect(looksAt(6, at('kazakhstan', null), info)).toBe('KZ');
  expect(looksAt(6, at('france'), info)).toBe('FR');
  // Not installed, but known by the overview.
  expect(looksAt(6, at(null), info)).toBe('');
  // The whole world is in view, whatever is in the middle.
  expect(looksAt(2, at('kazakhstan'), info)).toBe('');
  // The sea and an answer that has not come change nothing.
  expect(looksAt(6, at(null, null), info)).toBeNull();
  expect(looksAt(6, null, info)).toBeNull();
});
