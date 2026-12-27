import { expect, it } from 'vitest';
import { summitOf, SUMMITS } from './summits';

it('every summit is found by its names, and a place that only begins alike is not one', () => {
  for (const s of SUMMITS) for (const n of Object.values(s.names)) if (/^[a-zа-я]/i.test(n) && !/кения|камерун|kenya|cameroon/i.test(n)) expect(summitOf(n)?.names.en, n).toBe(s.names.en);
  for (const n of ['Олимпийский стадион', 'Аэропорт Логан', 'Logan Airport', 'Рысь', 'Кения', 'Камерун', 'Апостол']) expect(summitOf(n), n).toBeUndefined();
});
