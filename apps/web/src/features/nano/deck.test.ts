import type { LngLat } from '@jafari/maps';
import { describe, expect, it, vi } from 'vitest';
import type { Indicator, Territory } from '../../lib/statistics';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
const { chartOfTable, indicatorOf, yearsOf } = await import('./deck-chart');
const { sightOf, wayThrough } = await import('./deck-tour');
const { order } = await import('./showcase');
const { readScript } = await import('./script');
const { codeOf } = await import('./DeckViews');
const { understandTable } = await import('./own-table');

const table = understandTable({ rows: [['Филиал', 'Город', 'Выручка, ₸', 'Дата'], ['А', 'Алматы', 100, '01.02.2026'], ['Б', 'Астана', 40, '01.01.2026'], ['В', 'Алматы', 60, '01.03.2026'], ['Г', 'Шымкент', 10, '01.03.2026'], ['Д', 'Астана', null, '01.01.2026']], comma: 'decimal' } as never);
const spots = table.cells.map(() => null);
const made = (text: string) => chartOfTable(text, table, spots, new Map(), 'ru');

describe('charts', () => {
  it('sums a column by another one, the greatest first', () => {
    const c = made('График выручки по городам')!;
    expect(c.data).toMatchObject({ is: 'bars', bars: [{ name: 'Алматы', value: 160 }, { name: 'Астана', value: 40 }, { name: 'Шымкент', value: 10 }] });
  });
  it('draws the rows themselves, and leaves out those without a number', () => {
    const c = made('Диаграмма по таблице')!;
    expect(c.data.is === 'bars' && c.data.bars.map((b) => [b.name, b.value])).toEqual([['А', 100], ['В', 60], ['Б', 40], ['Г', 10]]);
  });
  it('does not take a question about something else for one of the table', () => {
    for (const t of ['График населения Японии', 'График температуры в Астане', 'Chart of inflation in Turkey']) expect([t, made(t)]).toEqual([t, null]);
  });
  it('knows what is meant in three languages', () => {
    const all = { 'График населения Казахстана': 'population', 'Қазақстан халқының графигі': 'population', 'population of Japan': 'population', 'ВВП на душу населения': 'gdp_per_person', 'рост населения': 'population_growth', 'Инфляция в Турции': 'inflation', 'ЖІӨ': 'gdp', 'безработица': 'unemployment', 'life expectancy': 'life_expectancy', 'температура в Астане': null };
    for (const [t, id] of Object.entries(all)) expect([t, indicatorOf(t)]).toEqual([t, id]);
  });
  it('has a gap where a year has no number, and no line of one point', () => {
    const i = { id: 'x', names: { ru: 'Икс' }, unit: '%', decimals: 1, years: [1990, 1991, 1992] } as unknown as Indicator;
    const u = (code: string, x: (number | null)[]) => ({ code, names: { ru: code }, values: { x } }) as unknown as Territory;
    const c = yearsOf(i, [u('A', [1, null, 3]), u('B', [null, null, 5])], 'ru')!;
    expect(c.is === 'lines' && c.lines.map((l) => [l.name, l.points.map((p) => p.x)])).toEqual([['A', [1990, 1992]]]);
    expect(yearsOf(i, [u('B', [null, null, 5])], 'ru')).toBeNull();
  });
});

describe('a guide through a town', () => {
  const card = (name: string, at: LngLat, attrs: Record<string, string>, cls = 'attraction') => ({ name, names: {}, position: at, class: cls, attrs, address: null });
  it('stops only where something is known', () => {
    expect(sightOf(card('Лев', [0, 0], { kind: 'tourism=attraction', wikidata: 'Q140' }))).toBeNull();
    expect(sightOf(card('Дом', [0, 0], {}))).toBeNull();
    expect(sightOf(card('Башня', [0, 0], { kind: 'historic=monument', wikidata: 'Q1', height: '97 m', 'building:levels': '27', 'addr:street': 'Гоголя', 'addr:housenumber': '40В' }, 'monument'))).toMatchObject({ height: 97, floors: 27, address: 'Гоголя, 40В' });
    expect(sightOf(card('Дом', [0, 0], { wikidata: 'Q1', website: 'x', height: 'about 5' }))!.height).toBeNull();
  });
  it('goes from one to the nearest, never twice into one yard', () => {
    const s = (name: string, lon: number, worth: number) => ({ name, at: [lon, 0] as LngLat, class: 'museum', height: null, floors: null, address: null, worth });
    expect(wayThrough([s('far', 0.05, 5), s('near', 0.01, 3), s('yard', 0.0105, 2), s('mid', 0.03, 9)], [0, 0]).map((x) => x.name)).toEqual(['near', 'mid', 'far']);
  });
});

describe('a script', () => {
  it('is a place, a dash and words', () => {
    expect(readScript('Алматы — Наш офис\n\n2. Нью-Йорк - второй: большой\n— Мы везде\nКызылорда\nParis: hello')).toEqual([
      { place: 'Алматы', words: 'Наш офис' }, { place: 'Нью-Йорк', words: 'второй: большой' }, { place: '', words: 'Мы везде' }, { place: 'Кызылорда', words: '' }, { place: 'Paris', words: 'hello' },
    ]);
  });
});
it('the screen in a hall shows every city once before it begins again', () => {
  const all = order(5, 3, 2);
  expect(all.filter((x) => x.is === 'city').map((x) => x.n)).toEqual([2, 3, 4, 0, 1]);
  expect(all.filter((x) => x.is === 'event').length).toBe(2);
  expect(order(4, 0).every((x) => x.is === 'city')).toBe(true);
});
it('the code for another site cannot break out of its attributes', () => {
  const doc = new DOMParser().parseFromString(codeOf('https://m.kz', '#q="><script>x</script>&l=a', 'wide', 'A "map"'), 'text/html');
  expect(doc.querySelectorAll('script').length).toBe(0);
  expect(doc.querySelector('iframe')!.getAttribute('src')).toBe('https://m.kz/embed#q="><script>x</script>&l=a');
  expect(doc.querySelector('iframe')!.title).toBe('A "map"');
});
