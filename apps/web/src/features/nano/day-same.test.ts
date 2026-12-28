import { expect, it } from 'vitest';
import { same } from './day-same';

it('a name with its land in brackets is the same, a shorter one is another town', () => {
  expect(same('Бернау (Бранденбург)', 'Бернау')).toBe(true);
  expect(same('Берн', 'Бернау')).toBe(false);
  expect(same('Конаев', 'Конаеве')).toBe(true);
});
