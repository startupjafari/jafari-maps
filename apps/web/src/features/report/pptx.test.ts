import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { light, lookOf, mixed } from './brand';
import { makePptx } from './pptx';
import { crc32, zipOf } from './zip';

const jpeg = new Uint8Array(readFileSync(resolve(__dirname, '../../../tests/fixtures/vymyshlennoe-foto.jpg')));

describe('a presentation', () => {
  it('has all its parts, and no letter that XML does not allow', () => {
    const rows = Array.from({ length: 30 }, (_, i) => ({ name: `Строка ${i}`, value: String(i) }));
    const deck = { lang: 'ru' as const, title: 'Отчёт <A&B>\u0001', sub: 'Вымышленные данные', slides: [{ title: 'Карта', sub: 'Город', text: 'Текст', facts: [{ label: 'Людей', value: '1 000' }, { label: 'Высота', value: '800 м' }], picture: jpeg }, { title: 'График', bars: [{ name: 'А', value: 5, text: '5' }, { name: 'Б', value: -2, text: '−2' }] }, { title: 'Таблица', rows }], sources: { title: 'Источники', list: ['OpenStreetMap'] } };
    const b = makePptx(deck, { date: new Date('2026-12-27T00:00:00Z'), text: '27 декабря 2026' }, lookOf({ name: 'Вымысел', color: '#ffcc00', logo: '' }));
    const text = new TextDecoder().decode(b);
    expect(text).toContain('Отчёт &lt;A&amp;B&gt;');
    expect(text).not.toContain('&gt;\u0001');
    // The first, three with the thirty rows on three, and the sources.
    expect(text.match(/ppt\/slides\/slide\d+\.xml/g)!.length).toBeGreaterThan(7 * 2);
    // The picture is on two slides and in the file once.
    expect(new Set(text.match(/ppt\/media\/image\d+\.jpeg/g)).size).toBe(1);
    if (process.env.PPTX) writeFileSync(process.env.PPTX, b);
  });
});
it('a ZIP is read by its sums', () => {
  expect(crc32(new TextEncoder().encode('123456789'))).toBe(0xcbf43926);
  const b = zipOf([{ name: 'a.txt', data: 'привет' }]);
  expect(new DataView(b.buffer).getUint32(b.length - 22, true)).toBe(0x06054b50);
});
it('words on the colour of a company can be read, and its lines are not too pale', () => {
  const contrast = (a: string, b: string) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
  for (const color of ['#ffcc00', '#ffffff', '#000000', '#e30613', '#7f7f7f', '#00a651', '#2563eb', '#9fd3ff', '#8a8a8a', '#ff8800']) {
    const l = lookOf({ name: '', color, logo: '' });
    expect(contrast(l.on, l.band), color).toBeGreaterThan(4.4);
    expect(contrast(l.soft, l.band), color).toBeGreaterThan(2.4);
    expect(contrast(l.accent, '#ffffff'), color).toBeGreaterThan(3);
  }
  expect(mixed('#000000', '#ffffff', 0.5)).toBe('#808080');
});
