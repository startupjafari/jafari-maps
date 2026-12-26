import { readFileSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { describe, expect, it, vi } from 'vitest';
import { nanoDict } from '../../i18n/nano';
import type { PointForecast } from '../../lib/catalog';
import type { Happening } from '../command/model';
import { ApiError } from '../../lib/api';
import { patiently } from './make';
import { type Content, daysOf, layOut } from './pages';
import { jpegSize, Pdf, readFont } from './pdf';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }), Blob: process.getBuiltinModule('node:buffer').Blob }));

const font = (name: string) => readFont(new Uint8Array(readFileSync(`../../crates/mapengine/assets/Inter-${name}-subset.ttf`)));
const fonts = { text: font('Medium'), bold: font('SemiBold') };

/** What a reader that knows the format would find: every object where the table says, and the text by the table of letters. */
async function open(pdf: Pdf) {
  const bytes = Buffer.from(await (await pdf.save(new Date(0))).arrayBuffer());
  const s = bytes.toString('latin1');
  const table = Number(/startxref\n(\d+)/.exec(s)![1]);
  expect(s.slice(table, table + 4)).toBe('xref');
  const rows = [...s.slice(table).matchAll(/^(\d{10}) 00000 n $/gm)].map((m) => Number(m[1]));
  rows.forEach((at, i) => expect(s.slice(at, at + 12)).toMatch(new RegExp(`^${i + 1} 0 obj`)));
  const stream = (n: number) => {
    const at = rows[n - 1]!;
    const start = s.indexOf('stream\n', at) + 7;
    const length = Number(/\/Length (\d+) >>/.exec(s.slice(at, start))![1]);
    const raw = bytes.subarray(start, start + length);
    return s.slice(at, start).includes('FlateDecode') ? inflateSync(raw) : raw;
  };
  const letters = [8, 13].map((n) => new Map([...stream(n).toString('latin1').matchAll(/<(\w{4})> <(\w{4})>/g)].map((m) => [m[1]!, String.fromCharCode(parseInt(m[2]!, 16))])));
  const pages = [...s.matchAll(/\/Contents (\d+) 0 R/g)].map((m) => stream(Number(m[1])).toString('latin1'));
  const text = pages.map((p) => [...p.matchAll(/\/(text|bold) .*?<(\w*)> Tj/g)].map((m) => m[2]!.match(/.{4}/g)!.map((g) => letters[m[1] === 'text' ? 0 : 1]!.get(g)).join('')));
  return { bytes, text, stream };
}

const quake = (value: number): Happening => ({ id: `usgs/${value}`, source: 'usgs', object: `${value}`, kind: 'earthquake', level: 'warning', value, names: { en: '88 km SE of Shinmachi' }, at: 0, position: [70, 42], observed: 0, status: 'current', also: [] });
const content = (more: Partial<Content> = {}): Content => ({
  lang: 'kk', name: 'Шымкент қаласы, Түркістан облысы', sub: 'Қала', at: [69.6, 42.32], made: new Date(0), near: null, around: null,
  facts: [{ id: 'people', label: 'Халқы', value: 1_200_000, digits: 0, unit: '' }],
  forecast: null, nearby: [{ name: 'Білім', n: 12, color: '#2563eb' }, { name: 'Нет', n: 0, color: '#2563eb' }],
  risks: { quakes: { list: [quake(5.1), quake(4.2)], more: false }, fires: { list: [], more: false }, volcanoes: null },
  sources: ['OpenStreetMap contributors'], ...more,
});

describe('the font', () => {
  it('has every letter of the report in three languages', () => {
    for (const d of Object.values(nanoDict))
      for (const v of [...Object.values(d.pdf), ...Object.values(d.facts)]) {
        const s = typeof v === 'string' ? v : (v as (a: unknown, b: unknown) => string)('7', '8');
        expect([...s].filter((c) => !fonts.text.glyph(c.codePointAt(0)!) || !fonts.bold.glyph(c.codePointAt(0)!)), s).toEqual([]);
      }
  });
});

describe('the file', () => {
  it('can be opened, and its text can be read again', async () => {
    const { text, stream } = await open(layOut(content(), fonts));
    const all = text.flat();
    expect(all).toContain('Шымкент қаласы, Түркістан облысы');
    expect(all).toContain('1\u00A0200\u00A0000');
    expect(all.some((s) => s.includes('M\u00A05,1'))).toBe(true);
    expect(all).toContain('1 / 1 бет');
    expect(all).toContain('Білім');
    expect(all).not.toContain('Нет');
    // The font is there whole.
    expect(stream(7).length).toBe(fonts.text.bytes.length);
  });
  it('goes on to the next page, with their number on each', async () => {
    const { text } = await open(layOut(content({ lang: 'en', sources: Array.from({ length: 1500 }, (_, i) => `Source${i}`) }), fonts));
    expect(text.length).toBeGreaterThan(1);
    text.forEach((p, i) => expect(p).toContain(`Page ${i + 1} of ${text.length}`));
    expect(text.flat().join(' ').match(/Source\d+/g)).toHaveLength(1500);
  });
  it('says what is not known instead of nothing', async () => {
    const { text } = await open(layOut(content({ lang: 'en', risks: { quakes: null, fires: null, volcanoes: null }, facts: [], nearby: null }), fonts));
    expect(text.flat().filter((s) => s === 'No data')).toHaveLength(2);
  });
  it('writes letters it does not have as a question mark', async () => {
    const pdf = new Pdf(fonts, 'x');
    pdf.page();
    pdf.text('東A', 10, 10);
    expect((await open(pdf)).text[0]).toEqual(['?A']);
    expect(pdf.can('東')).toBe(false);
  });
  it('breaks lines and long words', () => {
    const pdf = new Pdf(fonts, 'x');
    for (const l of pdf.wrap(`one two ${'x'.repeat(200)} three`, 100, 10)) expect(pdf.width(l, 10)).toBeLessThanOrEqual(100);
    expect(pdf.wrap(`a ${'x'.repeat(200)} b`, 100, 10).join('').replaceAll(' ', '')).toBe(`a${'x'.repeat(200)}b`);
  });
});

it('finds the size of a JPEG', () => {
  expect(jpegSize(Uint8Array.of(0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc0, 0, 17, 8, 1, 44, 2, 88, 3, 0, 0))).toEqual({ width: 600, height: 300 });
  expect(() => jpegSize(new Uint8Array(40))).toThrow();
});

it('leaves out a day the model hardly knows', () => {
  const at = (h: number) => new Date(2026, 0, 1, h).getTime();
  const times = [22, 23, 24, 30, 36, 42].map((h) => ({ at: at(h), values: { temperature: { value: h, from: null }, wind: { value: h / 10, from: null } } }));
  expect(daysOf({ times } as unknown as PointForecast)).toEqual([{ at: at(24), low: 24, high: 42, wind: 4.2 }]);
});

it('asks a busy server again, and gives up on a refusal', async () => {
  const { signal } = new AbortController();
  const busy = vi.fn().mockRejectedValueOnce(new ApiError('overloaded', 503, '', 0)).mockResolvedValue(7);
  expect(await patiently(busy, signal)).toBe(7);
  const wrong = vi.fn().mockRejectedValue(new ApiError('bad_request', 400, ''));
  expect(await patiently(wrong, signal)).toBeNull();
  expect(wrong).toHaveBeenCalledTimes(1);
});
