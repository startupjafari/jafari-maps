import { describe, expect, it, vi } from 'vitest';
import type { LngLat } from '@jafari/maps';
import { sheetDict } from '../../i18n/nano-sheet';
import type { Territory } from '../../lib/statistics';
import type { Cell } from './own-read';
import type { Doc } from './own-docs';
import { searchDocs } from './own-docs';
import type { Before } from './own-store';
import { nameOf, understandTable } from './own-table';
import { checkTable } from './sheet-check';
import { compareTables, joinTables } from './sheet-join';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
const of = (rows: Cell[][], at?: (LngLat | null)[], name = 'a.xlsx'): Before => {
  const table = understandTable({ rows, comma: 'decimal', skipped: 0, ...(at && { at: [null, ...at] }) });
  return { name, table, spots: table.at.map((p) => p && { at: p, sure: 'file', as: '' }) };
};
const land = (code: string, ru: string): Territory => ({ code, level: 'country', parent: null, names: { ru, kk: ru, en: ru }, at: [0, 0], area: null, values: {} });
const box = (w: number, s: number, e: number, n: number): LngLat[][][] => [[[[w, s], [e, s], [e, n], [w, n], [w, s]]]];
const world = { lands: [land('AAA', 'Алфавия'), land('BBB', 'Бетия')], borders: { AAA: box(50, 40, 80, 55), BBB: box(20, 40, 50, 55) } };

describe('a check of a table', () => {
  const { table, spots } = of(
    [['Название', 'Адрес', 'Выручка', 'Дата'], ['А', 'Абая 1', 5, '01.02.2026'], ['Б', 'Абая 2', 6, '02.02.2026'], ['Б', 'Абая 2', 6, '02.02.2026'], ['Б', 'абая, 2', 8, '03.02.2026'], ['В', null, 'много', '04.02.2026'], ['Г', 'Абая 4', 7, '05.02.2026'], ['Д', 'Абая 5', 7, '05.02.2026'], ['Е', 'Абая 6', 5, '05.02.2026'], ['Ж', 'Абая 7', 9000, '05.02.2026'], ['З', 'Абая 8', 7, 'вчера'], ['И', 'Абая 9', 7, '05.02.2026']],
    [[70, 50], [71, 50], [71, 50], [71, 50], [72, 50], [50, 72], [30, 50], [0, 0], [49.9, 45], [73, 50], [74, 50]],
  );
  const found = checkTable(table, spots, world, 'ru').map((r) => [r.kind, r.what, r.rows]);
  it('finds what is wrong and nothing else', () => {
    expect(found).toEqual([
      ['twins', 'Одинаковые строки', [1, 2]],
      ['twins', 'Одно название и адрес', [1, 2, 3]],
      ['blank', 'Пусто: Адрес', [4]],
      ['wrong', 'Не число: Выручка', [4]],
      ['wrong', 'Намного больше остальных: Выручка', [8]],
      ['wrong', 'Не дата: Дата', [9]],
      ['wrong', 'Координаты 0, 0', [7]],
      ['outside', 'Похоже, широта и долгота переставлены', [5]],
      // 49.9 is seven kilometres over the border: that is how exact it is.
      ['outside', 'Точка стоит: Бетия. Ждали: Алфавия', [6]],
    ]);
  });
  it('the column of the country is believed more than the rest', () => {
    const t = of([['Название', 'Страна', 'n'], ['А', 'Бетия', 1], ['Б', 'Алфавия', 2]], [[70, 50], [71, 50]]);
    expect(checkTable(t.table, t.spots, world, 'ru').map((r) => r.rows)).toEqual([[0]]);
  });
});

describe('two tables', () => {
  const a = of([['Код', 'Филиал', 'Выручка'], ['007', 'Север', 10], ['008', 'Юг', 20], ['009', 'Запад', 30], ['010', 'Восток', 40]], [[70, 50], null, null, null]);
  it('are joined by a code, whatever its noughts, and nothing is guessed', () => {
    const b = of([['Код', 'Рейтинг'], [7, 4.5], [8, 3], [8, 5], [99, 1], [10, 2]], undefined, 'b.csv');
    const r = joinTables(a, b, null)!;
    expect([r.key, r.pairs, r.alone, r.other, r.twice]).toEqual(['Код', 2, [2], [3], [1]]);
    expect(r.table.columns.map((c) => c.title)).toEqual(['Код', 'Филиал', 'Выручка', 'Рейтинг']);
    expect(r.table.cells.map((x) => x[3])).toEqual([4.5, null, null, 2]);
    expect(r.spots[0]?.at).toEqual([70, 50]);
  });
  it('are joined by an address that is written in another way', () => {
    const x = of([['Название', 'Адрес', 'Город'], ['А', 'ул. Абая, 10', 'Алматы'], ['Б', 'пр. Достык 5', 'Алматы']]);
    const y = of([['Адрес', 'Город', 'План'], ['УЛ. АБАЯ 10', 'алматы', 100], ['пр. Достык, 5', 'Алматы', 200]]);
    expect(joinTables(x, y, 'адресу')!.table.cells.map((r) => r.at(-1))).toEqual([100, 200]);
  });
  it('without a common column say so', () => {
    expect(joinTables(a, of([['Имя', 'Возраст'], ['Аня', 5]]), null)).toBeNull();
  });
  it('two versions: added, removed, changed', () => {
    const b = of([['Код', 'Филиал', 'Выручка', 'План'], ['010', 'Восток', 44, 1], ['007', 'Север', 10, 2], ['011', 'Центр', 50, 3], ['008', 'Юг-2', 21, 4]]);
    const r = compareTables(a, b, null, sheetDict.ru.two);
    expect([r.added, r.removed, r.changed, r.same, r.more, r.less]).toEqual([1, 1, 2, 1, ['План'], []]);
    expect(r.table!.cells.map((c) => c.slice(0, 2))).toEqual([['изменено', 'Выручка: 40 → 44'], ['добавлено', null], ['изменено', 'Филиал: Юг → Юг-2; Выручка: 20 → 21'], ['удалено', null]]);
  });
  it('without a code compares whole rows, the same row twice is two', () => {
    const x = of([['Цвет', 'Вес'], ['a', 1], ['a', 1], ['b', 2]]);
    const y = of([['Цвет', 'Вес'], ['a', 1], ['b', 3], ['b', 2]]);
    const r = compareTables(x, y, null, sheetDict.ru.two);
    expect([r.key, r.added, r.removed, r.same]).toEqual([null, 1, 1, 2]);
  });
  it('the table of differences has names of its rows', () => {
    const r = compareTables(a, of([['Код', 'Филиал', 'Выручка'], ['007', 'Север', 11]]), null, sheetDict.ru.two);
    expect(r.table!.cells.length).toBe(4);
    expect(typeof nameOf(r.table!, 0)).toBe('string');
  });
});

it('documents are searched by words in any form and quoted as they are', () => {
  const doc = (name: string, lines: string[]): Doc => ({ id: name, name, place: 'Склад', at: [70, 50], added: 0, file: new Blob(), lines });
  const docs = [doc('a.docx', ['Договор аренды склада № 7.', 'Срок оплаты: до 5 числа.', 'Арендатор платит вовремя.']), doc('b.pdf', ['Оплата аренды вносится в срок.'])];
  expect(searchDocs(docs, 'аренда').map((q) => [q.doc.name, q.part])).toEqual([['a.docx', 1], ['b.pdf', 1]]);
  expect(searchDocs(docs, 'срок оплаты')[0]!.text).toBe('Срок оплаты: до 5 числа.');
  expect(searchDocs(docs, 'штраф')).toEqual([]);
  const long = doc('c.txt', [`${'слово '.repeat(100)}неустойка ${'ещё '.repeat(100)}`]);
  expect(searchDocs([long], 'неустойку')[0]!.text).toMatch(/^….*неустойка.*…$/);
});
