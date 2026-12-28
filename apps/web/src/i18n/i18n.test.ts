import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { makeFormat } from './quantities';
import { CLASS_KEYS, className } from './classes';
import en from './en';
import kk from './kk';
import ru from './ru';

const flat = (o: object, path = ''): [string, unknown][] =>
  Object.entries(o).flatMap(([k, v]) => (typeof v === 'object' && !Array.isArray(v) ? flat(v as object, `${path}${k}.`) : [[path + k, v] as [string, unknown]]));

describe('dictionaries', () => {
  it('have the same keys and no empty text', () => {
    const keys = flat(ru).map(([k]) => k);
    for (const d of [kk, en]) {
      expect(flat(d).map(([k]) => k)).toEqual(keys);
      for (const [k, v] of flat(d)) expect(v, k).not.toBe('');
    }
  });
  it('leave no untranslated Russian in Kazakh or Cyrillic in English', () => {
    const text = (d: object) => new Map(flat(d).filter((e): e is [string, string] => typeof e[1] === 'string'));
    for (const [k, v] of text(en)) expect(v, k).not.toMatch(/[а-яё]/i);
    // Words that are the same in both languages are short; a sentence is not.
    const r = text(ru);
    for (const [k, v] of text(kk)) if (v.split(' ').length > 2) expect(v, k).not.toBe(r.get(k));
  });
  it('decline', () => {
    expect([1, 3, 11, 21].map((n) => ru.search.found(n).replace('\u00a0', ' '))).toEqual(['1 результат', '3 результата', '11 результатов', '21 результат']);
    expect(en.search.found(1)).toBe('1\u00a0result');
    expect(kk.search.found(5)).toBe('5\u00a0нәтиже');
  });
  it('name every class of the geocore schema', () => {
    const schema = readFileSync('../../crates/geocore/src/schema.rs', 'utf8');
    const names = [...schema.matchAll(/^\s+[A-Z_]+ = \d+, "([a-z_]+)"/gm)].map((m) => m[1]!);
    expect(names.length).toBeGreaterThan(100);
    expect(names.filter((n) => !CLASS_KEYS.includes(n))).toEqual([]);
    expect(className('from_the_future', 'en')).toBe('Place');
  });
});

describe('quantities', () => {
  const f = makeFormat('ru', ru.units);
  const plain = (s: string) => s.replace(/\u00a0/g, ' ');
  it('round as people say them', () => {
    expect([12, 447, 998, 1540, 9960, 12_400].map((m) => plain(f.distance(m)))).toEqual(['12 м', '450 м', '1 км', '1,5 км', '10 км', '12 км']);
    expect([20, 3540, 3600, 5400, 90_000].map((s) => plain(f.duration(s)))).toEqual(['1 мин', '59 мин', '1 ч', '1 ч 30 мин', '1 д 1 ч']);
    expect([50.25, 25_000, 2.5e6].map((a) => plain(f.area(a)))).toEqual(['50,3 м²', '2,5 га', '2,5 км²']);
    expect([0, 2000, 5.2 * 1024 ** 2, 1000 * 1024 ** 2, 480 * 1024 ** 3].map((b) => plain(f.bytes(b)))).toEqual(['0 КБ', '2 КБ', '5,2 МБ', '1 ГБ', '480 ГБ']);
  });
});

it('writes Kazakh decimals with a comma', () => {
  expect(makeFormat('kk', kk.units).distance(1540)).toBe('1,5\u00a0км');
});
