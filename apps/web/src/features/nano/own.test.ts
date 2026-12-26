import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { deflateRawSync } from 'node:zlib';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ownDict } from '../../i18n/nano-own';
import type { Hit } from '../../lib/api';
import { answerOf, calculate } from './own';
import { type Query, readQuery } from './own-ask';
import { alike, AT_ONCE, Busy, findAll, judgeAddress, judgeTown, makeFinder, townNamed } from './own-find';
import { decode, FileProblem, LIMITS, readFile, serialDate } from './own-read';
import { measures, parseDate, parseNumber, parsePair, roleOf, type Table, toCsv, understandTable } from './own-table';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
afterEach(() => vi.unstubAllGlobals());

/* ---- real bytes ---- */

interface Part {
  name: string;
  data: string | Uint8Array;
  store?: boolean;
  flags?: number;
}
function zip(parts: Part[]): Uint8Array {
  const body: Buffer[] = [];
  const list: Buffer[] = [];
  let at = 0;
  for (const p of parts) {
    const plain = Buffer.from(p.data as string);
    const packed = p.store ? plain : deflateRawSync(plain);
    const name = Buffer.from(p.name);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(p.store ? 0 : 8, 8);
    local.writeUInt32LE(packed.length, 18);
    local.writeUInt32LE(plain.length, 22);
    local.writeUInt16LE(name.length, 26);
    const head = Buffer.alloc(46);
    head.writeUInt32LE(0x02014b50, 0);
    head.writeUInt16LE(p.flags ?? 0, 8);
    head.writeUInt16LE(p.store ? 0 : 8, 10);
    head.writeUInt32LE(packed.length, 20);
    // What it says of its size is a lie on purpose: nobody may trust it.
    head.writeUInt32LE(1, 24);
    head.writeUInt16LE(name.length, 28);
    head.writeUInt32LE(at, 42);
    body.push(local, name, packed);
    list.push(head, name);
    at += 30 + name.length + packed.length;
  }
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(parts.length, 10);
  end.writeUInt32LE(at, 16);
  return new Uint8Array(Buffer.concat([...body, ...list, end]));
}
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
function xlsx(sheets: string[], o: { shared?: string; styles?: string; date1904?: boolean; extra?: Part[] } = {}): Uint8Array {
  return zip([
    { name: 'xl/workbook.xml', data: `<workbook xmlns:r="${REL}">${o.date1904 ? '<workbookPr date1904="1"/>' : ''}<sheets>${sheets.map((_, i) => `<sheet name="Лист ${i + 1}" sheetId="${i + 1}" r:id="r${i}"/>`).join('')}</sheets></workbook>` },
    { name: 'xl/_rels/workbook.xml.rels', data: `<Relationships>${sheets.map((_, i) => `<Relationship Id="r${i}" Type="${REL}/worksheet" Target="/xl/worksheets/s${i}.xml"/>`).join('')}</Relationships>` },
    ...sheets.map((s, i) => ({ name: `xl/worksheets/s${i}.xml`, data: `<worksheet><sheetData>${s}</sheetData></worksheet>`, store: i % 2 === 1 })),
    ...(o.shared ? [{ name: 'xl/sharedStrings.xml', data: `<sst>${o.shared}</sst>` }] : []),
    ...(o.styles ? [{ name: 'xl/styles.xml', data: o.styles }] : []),
    ...(o.extra ?? []),
  ]);
}
const utf8 = (s: string) => new TextEncoder().encode(s);
const rowsOf = async (name: string, b: Uint8Array) => {
  const book = await readFile(name, b);
  return (await book.rows(book.first)).rows;
};
const fault = (b: Uint8Array, name = 'a.xlsx') => readFile(name, b).then(() => 'read', (e: unknown) => (e instanceof FileProblem ? e.fault : String(e)));
const fixture = (name: string) => new Uint8Array(readFileSync(resolve(import.meta.dirname, '../../../tests/fixtures', name)));
const tableOf = async (name: string, b: Uint8Array) => {
  const book = await readFile(name, b);
  return understandTable(await book.rows(book.first));
};

describe('text with separators', () => {
  it.each([
    ['a,b\n1,"x, ""y""\nz"\n', [['a', 'b'], ['1', 'x, "y"\nz']]],
    ['a;b\r\n1,5;2\r\n\r\n', [['a', 'b'], ['1,5', '2']]],
    ['Имя;Доля\nА;1,5\nБ;2,5\nВ;3,5\n', [['Имя', 'Доля'], ['А', '1,5'], ['Б', '2,5'], ['В', '3,5']]],
    ['a\tb\tc\n1\t\t3', [['a', 'b', 'c'], ['1', null, '3']]],
    ['sep=;\r\na;b\r\n1;2', [['a', 'b'], ['1', '2']]],
    ['name,size\ntube,5"\ntap,"6', [['name', 'size'], ['tube', '5"'], ['tap', '"6']]],
  ])('%j', async (text, rows) => expect(await rowsOf('a.csv', utf8(text))).toEqual(rows));

  it('is read in every encoding', async () => {
    const text = 'Город;Число\nАлматы;5';
    const rows = [['Город', 'Число'], ['Алматы', '5']];
    const le = Buffer.from(text, 'utf16le');
    const be = Buffer.from(le).swap16();
    const cp1251 = new Uint8Array([...text].map((c) => (c >= 'А' && c <= 'я' ? c.charCodeAt(0) - 0x350 : c.charCodeAt(0))));
    for (const b of [utf8(text), utf8(`\uFEFF${text}`), new Uint8Array([0xff, 0xfe, ...le]), new Uint8Array([0xfe, 0xff, ...be]), cp1251]) expect(await rowsOf('a.csv', b)).toEqual(rows);
    expect(decode(new Uint8Array(Buffer.from('id,name\n1,abc\n2,def', 'utf16le')))).toBe('id,name\n1,abc\n2,def');
  });
});

describe('a workbook', () => {
  const styles = '<styleSheet><numFmts><numFmt numFmtId="170" formatCode="dd\\.mm\\.yyyy"/><numFmt numFmtId="171" formatCode="#,##0.00&quot; days&quot;"/><numFmt numFmtId="172" formatCode="[Red]0.0%"/></numFmts><cellStyleXfs><xf numFmtId="14"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="170"/><xf numFmtId="171"/><xf numFmtId="172"/><xf numFmtId="22"/></cellXfs></styleSheet>';
  it('gives words, numbers, dates and percents as they are seen', async () => {
    const shared = '<si><t>Город</t></si><si><r><rPr><b/></rPr><t>Ал</t></r><r><t xml:space="preserve">маты </t></r><rPh sb="0" eb="1"><t>звук</t></rPh></si><si><t>A &amp; B &lt;b&gt; &#x4B0;_x000D_</t></si>';
    const sheet =
      '<row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>В ячейке</t></is></c></row><row r="5"><c r="A5" t="s"><v>1</v></c><c r="B5"><v>12.5</v></c><c r="C5" t="s"><v>2</v></c><c r="D5" s="1"><v>46022</v></c><c r="E5" s="2"><v>46022</v></c><c r="F5" s="3"><v>7</v></c><c r="G5" s="4"><v>0.123</v></c><c r="H5" s="5"><v>46022.5</v></c><c r="I5" t="e"><v>#N/A</v></c><c r="J5" t="str"><f>A1&amp;"x"</f><v>готово</v></c><c r="K5" t="b"><v>1</v></c></row>';
    expect(await rowsOf('a.xlsx', xlsx([sheet], { shared, styles }))).toEqual([['Город', null, 'В ячейке'], ['Алматы', 12.5, 'A & B <b> Ұ', '2025-12-31', '2025-12-31', 7, '12.3%', '2025-12-31T12:00', null, 'готово', 'TRUE']]);
  });
  it('opens on the first sheet that is not empty, and the others can be chosen', async () => {
    const book = await readFile('a.xlsx', xlsx(['', '<row><c><v>1</v></c><c><v>2</v></c></row>', '<x:row xmlns:x="m"><x:c><x:v>3</x:v></x:c></x:row>']));
    expect([book.sheets, book.first]).toEqual([['Лист 1', 'Лист 2', 'Лист 3'], 1]);
    expect((await book.rows(1)).rows).toEqual([[1, 2]]);
    expect((await book.rows(2)).rows).toEqual([[3]]);
  });
  it('knows both beginnings of time', () => {
    expect([serialDate(1, false), serialDate(59, false), serialDate(61, false), serialDate(1, true)]).toEqual(['1900-01-01', '1900-02-28', '1900-03-01', '1904-01-02']);
  });
  it('was saved by Microsoft Excel itself', async () => {
    const book = await readFile('a.xlsx', new Uint8Array(readFileSync(resolve(import.meta.dirname, '../../../../../crates/dataengine/tests/data/stat_doctors.xlsx'))));
    const all = await Promise.all(book.sheets.map(async (_, i) => (await book.rows(i)).rows));
    expect(book.sheets.length).toBe(3);
    expect(all.flat(2).some((c) => typeof c === 'string' && /[а-я]{4}/i.test(c))).toBe(true);
    expect(all.flat(2).some((c) => typeof c === 'number')).toBe(true);
  });
});

describe('files that harm or cannot be read', () => {
  it('says what is wrong', async () => {
    const good = xlsx(['<row><c><v>1</v></c></row>']);
    expect(await fault(new Uint8Array())).toBe('empty');
    expect(await fault(utf8('\n\n  \n'), 'a.csv')).toBe('empty');
    expect(await fault(xlsx(['']))).toBe('empty');
    expect(await fault(new Uint8Array([0xd0, 0xcf, 0x11, 0xe0, 1, 2, 3]), 'a.xls')).toBe('old');
    expect(await fault(new Uint8Array([0xd0, 0xcf, 0x11, 0xe0, 9, 9, ...Buffer.from('EncryptedPackage', 'utf16le')]))).toBe('locked');
    expect(await fault(zip([{ name: 'xl/workbook.xml', data: 'x', flags: 1 }]))).toBe('locked');
    expect(await fault(zip([{ name: 'word/document.xml', data: 'x' }]))).toBe('noaddress');
    expect(await fault(utf8('%PDF-1.7'), 'a.pdf')).toBe('scan');
    expect(await fault(utf8('<html><table>'), 'a.xls')).toBe('kind');
    expect(await fault(new Uint8Array([1, 0, 0, 0, 5, 0, 7, 7, 0, 0]), 'a.csv')).toBe('kind');
    expect(await fault({ length: LIMITS.bytes + 1 } as Uint8Array)).toBe('big');
    expect(await fault(utf8('a,b\n'.repeat(LIMITS.rows + 2)), 'a.csv')).toBe('rows');
    expect(await fault(utf8(','.repeat(300) + '1'), 'a.csv')).toBe('wide');
    expect(await fault(xlsx(['<row><c r="XFD1"><v>1</v></c></row>']))).toBe('wide');
    expect(await fault(good.slice(0, good.length - 30))).toBe('broken');
  });
  it('never fails in another way, wherever the file is cut or spoiled', async () => {
    const good = xlsx(['<row r="1"><c r="A1" t="s"><v>0</v></c></row>'], { shared: '<si><t>я</t></si>' });
    for (let i = 5; i < good.length; i += 7) {
      const bad = good.slice();
      bad[i] = bad[i]! ^ 0xff;
      expect(await fault(bad)).toMatch(/^(read|broken|kind|locked|empty|bomb|wide)$/);
      expect(await fault(good.slice(0, i))).toMatch(/^(broken|kind)$/);
    }
  });
  it('stops a bomb by what comes out of it, not by what it promises', async () => {
    const bomb = xlsx([''], { shared: `<si><t>${' '.repeat(LIMITS.unpacked)}</t></si>` });
    expect(bomb.length).toBeLessThan(1_000_000);
    expect(await fault(bomb)).toBe('bomb');
  }, 60_000);
  it('does not open entities of a file', async () => {
    const shared = '<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;">]><si><t>&b;</t></si>';
    expect(await fault(xlsx(['<row><c t="s"><v>0</v></c></row>'], { shared }))).toBe('broken');
    expect(await rowsOf('a.xlsx', xlsx(['<row><c t="s"><v>0</v></c></row>'], { shared: '<si><t>&bad;</t></si>' }))).toEqual([['&bad;']]);
  });
});

describe('GeoJSON', () => {
  it('gives its points', async () => {
    const f = (type: string, coordinates: unknown, properties: unknown) => ({ type: 'Feature', geometry: { type, coordinates }, properties });
    const t = await tableOf('a.geojson', utf8(JSON.stringify({ type: 'FeatureCollection', features: [f('Point', [71.4, 51.1], { name: 'А', n: 5, x: { y: 1 } }), f('LineString', [[1, 2], [3, 4]], { q: 1 }), f('MultiPoint', [[1, 2], [3, 4]], { name: 'Б', n: 7 }), f('Point', [500, 2], {})] })));
    expect(t.at).toEqual([[71.4, 51.1], [2, 3], [1, 2], [3, 4]]);
    expect([t.columns.map((c) => c.title), t.skipped]).toEqual([['name', 'n', 'q'], 1]);
    expect(await fault(utf8('{"type":"FeatureCollection","features":[]}'), 'a.json')).toBe('nopoints');
    expect(await fault(utf8('{"a":'), 'a.json')).toBe('broken');
    expect(await fault(utf8('{"a":1}'), 'a.json')).toBe('kind');
  });
});

describe('numbers, dates and places as people write them', () => {
  it.each([
    ['1 234,56 ₸', 1234.56], ['1\u00A0234\u00A0567', 1234567], ['1,234.56', 1234.56], ['1.234,56', 1234.56], ['1,234,567', 1234567], ['$1,234.50', 1234.5], ['(15)', -15], ['−5,5', -5.5], ['5 млн ₸', 5e6], ['12,5 %', 12.5],
    ['+7 701 123 45 67', null], ['8 (727) 250-00-00', null], ['007', null], ['ул. Абая 10', null], ['н/д', null], ['1.2.3', null], ['12 34', null], ['123456789012345678', null],
  ])('%s', (s, v) => expect(parseNumber(s)?.value ?? null).toBe(v));
  it('reads dates', () => {
    expect([parseDate('2026-12-31'), parseDate('31.12.2026'), parseDate('12/31/2026')].map((d) => d && new Date(d).toISOString().slice(0, 10))).toEqual(['2026-12-31', '2026-12-31', '2026-12-31']);
    expect([parseDate('31.02.2026'), parseDate('10')]).toEqual([null, null]);
  });
  it('reads places in one cell', () => {
    expect([parsePair('43.25, 76.95'), parsePair('43,25; 76,95'), parsePair('POINT(76.95 43.25)')]).toEqual([[76.95, 43.25], [76.95, 43.25], [76.95, 43.25]]);
    expect(parsePair('43°15\'0"N 76°57\'0"E')!.map((v) => +v.toFixed(3))).toEqual([76.95, 43.25]);
    expect([parsePair('Алматы, 10'), parsePair('0.0, 0.0'), parsePair('1.5, 2.5, 3.5')]).toEqual([null, null, null]);
  });
});

describe('what the columns are', () => {
  it('of the example with places', async () => {
    const t = await tableOf('a.xlsx', fixture('vymyshlennye-filialy.xlsx'));
    expect(t.columns.map((c) => [c.label, c.unit, c.scale, c.kind, c.role])).toEqual([
      ['Филиал', '', 1, 'text', 'name'], ['Город', '', 1, 'text', 'city'], ['Широта', '', 1, 'number', 'lat'], ['Долгота', '', 1, 'number', 'lon'], ['Выручка', 'млн\u00A0₸', 1e6, 'number', null], ['План', 'млн\u00A0₸', 1e6, 'number', null],
      ['Прибыль', 'млн\u00A0₸', 1e6, 'number', null], ['Сотрудники', '', 1, 'number', null], ['Доля онлайн', '%', 1, 'percent', null], ['Открыт', '', 1, 'date', null],
    ]);
    expect([t.cells.length, t.totals, t.at.filter(Boolean).length]).toEqual([24, 1, 24]);
    expect(measures(t)).toEqual([4, 5, 6, 7, 8]);
  });
  it('of the example with addresses', async () => {
    const t = await tableOf('a.csv', fixture('vymyshlennye-adresa.csv'));
    expect([roleOf(t, 'name'), roleOf(t, 'city'), roleOf(t, 'address')]).toEqual([0, 1, 2]);
    expect(t.columns.map((c) => c.kind)).toEqual(['text', 'text', 'text', 'number', 'number', 'text', 'text']);
    expect(t.values[0]![3]).toBe(5250000.5);
    expect([t.cells.length, t.totals]).toEqual([7, 1]);
  });
  it('without a header, with one column, and with a comma that can be two things', async () => {
    const list = await tableOf('a.txt', utf8('Алматы, Абая 10\n'.repeat(1) + 'Астана, Кенесары 40\n'));
    expect(list.cells.length).toBe(2);
    const one = await tableOf('a.csv', utf8('"Алматы, Абая 10"\n"Астана, Кенесары 40"\n'));
    expect([roleOf(one, 'address'), one.cells.length]).toEqual([0, 2]);
    const us = await tableOf('a.csv', utf8('name,sum\na,"1,234"\nb,"12,500"\n'));
    expect(us.values.map((r) => r[1])).toEqual([1234, 12500]);
    const ru = await tableOf('a.csv', utf8('name;sum\na;1,234\nb;12,5\n'));
    expect(ru.values.map((r) => r[1])).toEqual([1.234, 12.5]);
  });
});

describe('the search for addresses', () => {
  const hit = (name: string, address: string, cls = 'building', score = 0.87, position: [number, number] = [76.94, 43.24]): Hit => ({ id: name + address, class: cls, name, address, position, bbox: null, distance: null, score });
  const almaty: [number, number] = [76.9457, 43.2364];
  const a = (address: string, city = 'Алматы') => ({ address, city, country: '' });
  it('believes only what fits', () => {
    expect(judgeAddress(a('пр. Абая, 10, офис 5'), almaty, [hit('проспект Абая 10', 'Бостандыкский район, Алматы')]).sure).toBe('sure');
    expect(judgeAddress(a('Абай даңғылы 10'), almaty, [hit('проспект Абая 10', 'Алматы')]).sure).toBe('sure');
    // Another house, the road itself, another street, another town.
    expect(judgeAddress(a('Абая 12'), almaty, [hit('проспект Абая 10', 'Алматы')]).sure).toBe('rough');
    expect(judgeAddress(a('Абая 12'), almaty, [hit('проспект Абая', 'Алматы', 'secondary')]).sure).toBe('rough');
    expect(judgeAddress(a('Абая 10'), almaty, [hit('улица Монке би 10', 'Алматы')]).sure).toBe('none');
    expect(judgeAddress(a('Абая 10'), almaty, [hit('улица Абая 10', 'Шымкент', 'building', 0.9, [69.6, 42.3])]).sure).toBe('none');
    expect([alike('mangilik', 'mangilik'), alike('10', '11'), alike('abaia', 'satpaeva')]).toEqual([true, false, false]);
  });
  it('does not choose between two towns of one name', () => {
    const town = (address: string, position: [number, number], score = 0.93) => hit('Степное', address, 'village', score, position);
    const two = [town('Казахстан', [70, 50]), town('Россия', [50, 52])];
    expect(judgeTown('Степное', '', two).sure).toBe('rough');
    expect(judgeTown('Степное', 'Россия', two)).toMatchObject({ sure: 'sure', at: [50, 52] });
    expect(judgeTown('Абракадабринск', '', [hit('Абрау', 'Россия', 'village', 0.7)]).sure).toBe('none');
  });

  it('finds a town by its name in any case, and not what only looks like it', async () => {
    vi.stubGlobal('fetch', async (u: string) => {
      const q = new URL(u, 'http://x').searchParams.get('q');
      return new Response(JSON.stringify({ hits: q === 'Астана' ? [hit('Астана', 'Казахстан', 'city', 0.94, [71.4, 51.1])] : [hit('Astaani', 'Пакистан', 'village', 0.9, [70, 33])] }));
    });
    expect(await townNamed('Астаны', [], 'ru', 'world', signal())).toEqual({ at: [71.4, 51.1], name: 'Астана' });
    expect(await townNamed('Астаны', ['Астана'], 'ru', 'world', signal())).toMatchObject({ name: 'Астана' });
  });

  const signal = () => new AbortController().signal;
  it('asks four at once, one address once, and waits when it is told to', async () => {
    let [now, most, asked] = [0, 0, 0];
    vi.stubGlobal('fetch', async () => {
      most = Math.max(most, ++now);
      const mine = ++asked;
      await new Promise((r) => setTimeout(r, 2));
      now--;
      return mine === 3 ? new Response('{}', { status: 429, headers: { 'retry-after': '7' } }) : new Response(JSON.stringify({ hits: [hit('Город', '', 'city', 0.95)] }));
    });
    const waits: number[] = [];
    const slept: number[] = [];
    let clock = 1_000_000;
    const time = vi.spyOn(Date, 'now').mockImplementation(() => clock);
    const one = makeFinder('ru', 'world', signal(), (s) => waits.push(s), async (ms) => void (slept.push(ms), (clock += ms)));
    const list = Array.from({ length: 20 }, (_, i) => ({ key: String(i), address: { address: '', city: i < 10 ? `Город ${i}` : 'Город', country: '' } }));
    const got: string[] = [];
    await findAll(list, one, (k) => got.push(k));
    time.mockRestore();
    expect([got.length, most <= AT_ONCE, asked]).toEqual([20, true, 12]);
    expect([Math.max(...waits), slept[0]]).toEqual([7, 7000]);
  });
  it('gives up when the server stays busy, and stops when it is told to', async () => {
    vi.stubGlobal('fetch', async () => new Response('{}', { status: 503 }));
    let clock = 0;
    const time = vi.spyOn(Date, 'now').mockImplementation(() => clock);
    await expect(makeFinder('ru', 'w', signal(), undefined, async (ms) => void (clock += ms))({ address: '', city: 'А', country: '' })).rejects.toBeInstanceOf(Busy);
    time.mockRestore();
    const gone = new AbortController();
    gone.abort();
    await expect(makeFinder('ru', 'w', gone.signal)({ address: '', city: 'А', country: '' })).rejects.toMatchObject({ name: 'AbortError' });
  });
});

describe('questions about the table', async () => {
  const t = await tableOf('a.xlsx', fixture('vymyshlennye-filialy.xlsx'));
  const none = new Map<string, number>();
  const read = (text: string, table: Table = t, picked = none) => readQuery(text, table, picked);
  const query = (text: string): Query | null => {
    const r = read(text);
    return r && 'query' in r ? r.query : null;
  };
  const [CITY, REVENUE, PLAN, PROFIT, STAFF, ONLINE] = [1, 4, 5, 6, 7, 8];

  it.each<[string, object]>([
    ['покажи филиалы с выручкой ниже плана', { operation: { do: 'filter' }, conditions: [{ column: REVENUE, than: 'lt', value: { column: PLAN } }] }],
    ['Какие филиалы не выполнили план?', { conditions: [{ column: REVENUE, than: 'lt', value: { column: PLAN } }] }],
    ['кто выполнил план', { conditions: [{ column: REVENUE, than: 'ge', value: { column: PLAN } }] }],
    ['табысы жоспардан төмен филиалдар', { conditions: [{ column: REVENUE, than: 'lt', value: { column: PLAN } }] }],
    ['show branches with revenue below plan', { conditions: [{ column: REVENUE, than: 'lt', value: { column: PLAN } }] }],
    ['где продажи больше 5 млн', { operation: { do: 'filter' }, conditions: [{ column: REVENUE, than: 'gt', value: 5 }] }],
    ['выручка не меньше 5 000 000 тенге', { conditions: [{ column: REVENUE, than: 'ge', value: 5_000_000 }] }],
    ['табысы 5 миллионнан көп', { conditions: [{ column: REVENUE, than: 'gt', value: 5 }] }],
    ['sales over 5 million', { conditions: [{ column: REVENUE, than: 'gt', value: 5 }] }],
    ['выручка от 5 до 10 млн', { conditions: [{ column: REVENUE, than: 'ge', value: 5 }, { column: REVENUE, than: 'le', value: 10 }] }],
    ['выручка больше 5 млн и прибыль меньше 1 млн', { conditions: [{ column: REVENUE, than: 'gt', value: 5 }, { column: PROFIT, than: 'lt', value: 1 }] }],
    ['прибыль ниже нуля', { conditions: [{ column: PROFIT, than: 'lt', value: 0 }] }],
    ['доля онлайн выше 30%', { conditions: [{ column: ONLINE, than: 'gt', value: 30 }] }],
    ['выручка выше среднего', { conditions: [{ column: REVENUE, than: 'gt', value: 'average' }] }],
    ['топ-5 по прибыли', { operation: { do: 'top', column: PROFIT, n: 5, low: false } }],
    ['Топ 3 филиала по выручке в Алматы', { operation: { do: 'top', column: REVENUE, n: 3, low: false }, values: [{ column: CITY, values: ['Алматы'] }] }],
    ['5 самых прибыльных филиалов', { operation: { do: 'top', column: PROFIT, n: 5, low: false } }],
    ['3 худших по прибыли', { operation: { do: 'top', column: PROFIT, n: 3, low: true } }],
    ['пайда бойынша топ-5', { operation: { do: 'top', column: PROFIT, n: 5, low: false } }],
    ['top 5 by profit', { operation: { do: 'top', column: PROFIT, n: 5, low: false } }],
    ['топ-3 города по прибыли', { operation: { do: 'group', by: CITY, column: PROFIT, how: 'sum', n: 3, low: false } }],
    ['сумма выручки', { operation: { do: 'aggregate', column: REVENUE, how: 'sum' } }],
    ['средняя прибыль в Астане', { operation: { do: 'aggregate', column: PROFIT, how: 'avg' }, values: [{ column: CITY, values: ['Астана'] }] }],
    ['минимум по выручке', { operation: { do: 'aggregate', column: REVENUE, how: 'min' } }],
    ['у кого самая большая прибыль', { operation: { do: 'aggregate', column: PROFIT, how: 'max' } }],
    ['орташа табыс', { operation: { do: 'aggregate', column: REVENUE, how: 'avg' } }],
    ['average profit', { operation: { do: 'aggregate', column: PROFIT, how: 'avg' } }],
    ['сколько сотрудников в Караганде', { operation: { do: 'aggregate', column: STAFF, how: 'sum' }, values: [{ column: CITY, values: ['Караганда'] }] }],
    ['сколько в Алматы', { operation: { do: 'count' }, values: [{ column: CITY, values: ['Алматы'] }] }],
    ['Алматыда қанша филиал бар?', { operation: { do: 'count' }, values: [{ column: CITY, values: ['Алматы'] }] }],
    ['how many branches in Almaty', { operation: { do: 'count' }, values: [{ column: CITY, values: ['Алматы'] }] }],
    ['филиалы в радиусе 100 км от Астаны', { operation: { do: 'filter' }, near: { km: 100, place: 'Астаны' }, values: [] }],
    ['Астанадан 100 км радиустағы филиалдар', { near: { km: 100, place: 'Астана' }, values: [] }],
    ['branches within 100 km of Astana', { near: { km: 100, place: 'Astana' }, values: [] }],
    ['топ-3 по прибыли в радиусе 300 км от Алматы', { operation: { do: 'top', column: PROFIT, n: 3, low: false }, near: { km: 300, place: 'Алматы' } }],
    ['сгруппируй по городу', { operation: { do: 'group', by: CITY, column: null, how: 'sum', n: null, low: false } }],
    ['қала бойынша топта', { operation: { do: 'group', by: CITY, column: null, how: 'sum', n: null, low: false } }],
    ['group by city', { operation: { do: 'group', by: CITY, column: null, how: 'sum', n: null, low: false } }],
    ['выручка по городам', { operation: { do: 'group', by: CITY, column: REVENUE, how: 'sum', n: null, low: false } }],
    ['покажи все', { operation: { do: 'all' } }],
    ['барлығын көрсет', { operation: { do: 'all' } }],
    ['show all branches', { operation: { do: 'all' } }],
    ['покажи филиалы в Усть-Каменогорске', { operation: { do: 'filter' }, values: [{ column: CITY, values: ['Усть-Каменогорск'] }] }],
    ['покажи прибыль', { operation: { do: 'paint', column: PROFIT } }],
    ['топ-2 по прибыли среди них', { among: true }],
  ])('%s', (text, q) => expect(query(text), JSON.stringify(read(text))).toMatchObject(q));

  it.each([
    'покажи землетрясения в Японии', 'лети в Париж', 'покажи Алматы', 'сравни Алматы и Астану', 'погода в Алматы', 'где сейчас горит?', 'отчёт по Астане', 'маршрут от Алматы до Астаны', 'сколько людей живёт в Алматы', 'чудеса света',
    'сколько километров от Алматы до Астаны', 'аэропорты в радиусе 100 км от Астаны', 'покажи весь мир', 'великие вершины мира', 'топ-5 вулканов', 'население Казахстана', 'show me Tokyo', 'покажи спутники', 'ближе', 'а ночью?', 'что взять с собой в Астану',
    'самый холодный город', 'где самая высокая гора', 'жер сілкінісін көрсет', 'Парижге ұш', 'how many people live in Astana', 'покажи планету', 'самая высокая температура', 'где сейчас холоднее всего',
  ])('leaves to the map: %s', (text) => expect(read(text)).toBeNull());

  it('says what the table does not have', () => {
    expect(read('топ-5 филиалов по марже')).toEqual({ lacks: 'column', word: 'марже' });
    expect(read('сколько филиалов в Риме')).toEqual({ lacks: 'value', word: 'Риме' });
    expect(read('выручка больше 5 млн за декабрь')).toEqual({ lacks: 'value', word: 'декабрь' });
  });

  it('asks which column is meant, and remembers', async () => {
    const two = await tableOf('a.csv', utf8('Магазин;Выручка 2025;Выручка 2026;План выручки\nА;1;2;3\nБ;4;5;6\n'));
    expect(read('топ-5 по выручке', two)).toEqual({ choice: { key: 'vyruchke', word: 'выручке', columns: [1, 2, 3] } });
    expect(read('топ-5 по выручке', two, new Map([['vyruchke', 2]]))).toMatchObject({ query: { operation: { column: 2 } } });
    expect(read('топ-5 по выручке 2026', two)).toMatchObject({ query: { operation: { column: 2 } } });
    expect(read('сумма плана выручки', two)).toMatchObject({ query: { operation: { column: 3 } } });
    expect(read('топ-5', t)).toMatchObject({ choice: { word: '', columns: [4, 5, 6, 7, 8] } });
  });

  it('understands its own examples in every language', () => {
    for (const lang of ['ru', 'kk', 'en'] as const) {
      const s = ownDict[lang].samples;
      expect(query(s.top('Выручка'))?.operation).toEqual({ do: 'top', column: REVENUE, n: 5, low: false });
      expect(query(s.less('Выручка', 'План'))?.conditions).toEqual([{ column: REVENUE, than: 'lt', value: { column: PLAN } }]);
      expect(query(s.group('Город'))?.operation).toMatchObject({ do: 'group', by: CITY, column: null });
      expect(query(s.sum('Выручка'))?.operation).toEqual({ do: 'aggregate', column: REVENUE, how: 'sum' });
    }
  });

  it('counts right', () => {
    const spots = t.at.map((at, i) => (i === 3 ? null : { at: at!, sure: 'file' as const, as: '' }));
    const all = t.cells.map((_, i) => i);
    const ask = (text: string, centre: Parameters<typeof answerOf>[4] = null) => answerOf(query(text)!, t, spots, all, centre, 'ru', 'f.xlsx');
    const col = (c: number) => t.values.map((r) => r[c]!);
    const below = ask('филиалы с выручкой ниже плана');
    expect(below.rows).toEqual(all.filter((i) => col(REVENUE)[i]! < col(PLAN)[i]!));
    expect(below.answer.title).toBe(`${below.rows!.length} из 24\u00A0строк`);
    const top = ask('топ-3 по прибыли');
    expect(top.rows!.map((i) => col(PROFIT)[i])).toEqual([...col(PROFIT)].sort((a, b) => b - a).slice(0, 3));
    expect(top.answer.rows).toHaveLength(3);
    expect(ask('сумма выручки').answer.title).toBe(`Сумма, Выручка: ${new Intl.NumberFormat('ru', { maximumFractionDigits: 2 }).format(col(REVENUE).reduce((a, b) => a + b, 0))}\u00A0млн\u00A0₸`);
    expect(ask('сколько в Алматы').answer).toMatchObject({ title: expect.stringContaining('4 из'), text: expect.stringContaining('Не на карте: 1') });
    expect(ask('филиалы в радиусе 50 км от Астаны', { at: [71.43, 51.13], name: 'Астана' }).rows).toHaveLength(3);
    expect(ask('выручка больше 900 млн')).toMatchObject({ rows: null, answer: { title: 'Ничего не подошло' } });
    expect(ask('сгруппируй по городу').answer.rows![0]).toMatchObject({ name: 'Алматы', value: '4\u00A0строки' });
    expect([calculate('median', [3, 1, 2]), calculate('median', [4, 1, 2, 3])]).toEqual([2, 2.5]);
  });
});

it('a file for a spreadsheet runs nothing', () => {
  expect(toCsv(['a', '=b'], [['=1+1', -5], ['-5,5', '+7 700'], ['@x', 'a;"b"\nc'], [' =1', '-1+cmd|x'], [null, 1.5]], ';')).toBe(`\uFEFFa;'=b\r\n'=1+1;-5\r\n-5,5;'+7 700\r\n'@x;"a;""b""\nc"\r\n' =1;'-1+cmd|x\r\n;1,5\r\n`);
});
