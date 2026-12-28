import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import { settings } from '../../lib/settings';
import { addressesIn, letterText, wordsOf } from './own-doc';
import { readPhotos } from './own-photo';
import { turnerOf } from './own-projection';
import { FileProblem, isProse, readFile } from './own-read';
import { middleOf } from './own-shape';
import { columnsOf } from './own-sqlite';
import { roleOf, understandTable } from './own-table';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
settings.set({ language: 'ru' });
const fixture = (name: string) => new Uint8Array(readFileSync(resolve(__dirname, '../../../tests/fixtures', name)));
const fault = (name: string, b: Uint8Array) => readFile(name, b).then((x) => x.rows(x.first)).then(() => 'read', (e: unknown) => (e instanceof FileProblem ? e.fault : String(e)));
const utf8 = (s: string) => new TextEncoder().encode(s);

describe('files of other map programs', () => {
  it('a shapefile in metres lies where it should, with its holes and its letters', async () => {
    const book = await readFile('a.zip', fixture('vymyshlennye-uchastki.zip'));
    const raw = await book.rows(0);
    const t = understandTable(raw);
    expect(book.sheets).toEqual(['uchastki']);
    expect(t.columns.map((c) => c.title)).toEqual(['Название', 'Площадь', 'Дата']);
    expect(t.cells).toEqual([['Участок «Вымысел»', 12.5, '2026-05-09'], ['Поле', 3, null]]);
    const area = raw.shapes![1]!;
    expect(area.type === 'Polygon' && area.coordinates.length).toBe(2);
    const [x, y] = (area as { coordinates: [number, number][][] }).coordinates[0]![0]!;
    // Of pyproj: better than a tenth of a metre.
    expect(Math.abs(x - 76.9)).toBeLessThan(1e-6);
    expect(Math.abs(y - 43.2)).toBeLessThan(1e-6);
    // Its middle is not in the hole.
    const [mx, my] = t.at[0]!;
    expect(mx > 76.92 && mx < 76.94 && my > 43.22 && my < 43.24).toBe(false);
  });
  it('a GeoPackage: many pages, long cells, a row without a place', async () => {
    const book = await readFile('a.gpkg', fixture('vymyshlennye-tochki.gpkg'));
    expect(book.sheets).toEqual(['Вымышленные точки']);
    const raw = await book.rows(0);
    expect([raw.rows.length, raw.skipped]).toEqual([300, 1]);
    const t = understandTable(raw);
    expect(t.columns.map((c) => c.title)).toEqual(['fid', 'name', 'Сумма', 'note']);
    expect(t.cells[6]!.slice(0, 3)).toEqual([8, 'Точка 7', 10.5]);
    expect(String(t.cells[6]![3]).length).toBe(1399);
    expect(Math.abs(t.at[299 - 1]![0] - (76.8 + 0.299))).toBeLessThan(1e-6);
  });
  it('a KMZ: points, lines, areas and their data', async () => {
    const raw = await (await readFile('a.kmz', fixture('vymyshlennye-mesta.kmz'))).rows(0);
    expect(raw.rows).toEqual([['name', 'Сумма'], ['Вымысел & Ко', 1200], ['Трасса', null], ['Зона', null]]);
    expect(raw.at).toEqual([null, [71.43, 51.13], [72, 51], [70.5, 50.5]]);
    expect(raw.shapes!.map((s) => s?.type)).toEqual([undefined, undefined, 'LineString', 'Polygon']);
    expect(raw.skipped).toBe(1);
  });
  it('a system that would lie a hundred metres off is refused, not guessed', () => {
    expect(turnerOf('PROJCS["Pulkovo 1942 / Gauss-Kruger zone 13",GEOGCS["Pulkovo 1942",DATUM["Pulkovo_1942",SPHEROID["Krassowsky 1940",6378245,298.3]]],PROJECTION["Transverse_Mercator"],UNIT["metre",1]]')).toBeNull();
    expect(turnerOf('')).toBeNull();
    expect(turnerOf('', 3857)!([8_570_000, 5_350_000])!.map((v) => +v.toFixed(3))).toEqual([76.986, 43.249]);
  });
  it('whatever is spoiled, it says so and never fails in another way', async () => {
    for (const name of ['vymyshlennye-uchastki.zip', 'vymyshlennye-tochki.gpkg', 'vymyshlennye-mesta.kmz', 'vymyshlennoe-pismo.docx', 'vymyshlennyi-akt.pdf', 'vymyshlennoe-foto.jpg']) {
      const whole = fixture(name);
      for (let i = 1; i < 40; i++) {
        const cut = whole.slice(0, Math.floor((whole.length * i) / 40));
        expect(await fault(name, cut)).not.toMatch(/Error/);
        const bad = whole.slice();
        for (let k = 0; k < 6; k++) bad[(i * 7919 + k * 104_729) % bad.length] = (i * 31 + k * 57) & 255;
        expect(await fault(name, bad)).not.toMatch(/Error/);
      }
    }
  });
  it('knows the columns of a table by the words that made it', () => {
    expect(columnsOf('CREATE TABLE "a b" ("fid" INTEGER PRIMARY KEY, [x y] TEXT DEFAULT \'a,b\', z DECIMAL(10,2), CONSTRAINT q UNIQUE (z))')).toEqual({ columns: ['fid', 'x y', 'z'], key: 0 });
    expect(columnsOf('CREATE TABLE a (x TEXT, id INTEGER, PRIMARY KEY (id))')).toEqual({ columns: ['x', 'id'], key: 1 });
  });
  it('the middle of a crescent is inside of it', () => {
    const at = middleOf({ type: 'Polygon', coordinates: [[[0, 0], [10, 0], [10, 10], [0, 10], [0, 9], [9, 9], [9, 1], [0, 1], [0, 0]]] })!;
    expect(at[0]).toBeGreaterThan(9);
  });
});

describe('addresses out of words', () => {
  it('of a letter in Word, with its table', async () => {
    const book = await readFile('a.docx', fixture('vymyshlennoe-pismo.docx'));
    expect(book.sheets).toEqual(['Таблица 1', 'Адреса из текста']);
    const t = understandTable(await book.rows(0));
    expect([roleOf(t, 'name'), roleOf(t, 'address'), roleOf(t, 'city')]).toEqual([0, 1, 2]);
    expect((await book.rows(1)).rows.slice(1).map((r) => r.slice(0, 2))).toEqual([['г. Алматы, пр. Абая, д. 10, офис 5', 'Алматы'], ['ул. Сатпаева, 22', 'Алматы'], ['проспект Мәңгілік Ел 55', 'Астана']]);
  });
  it('of a PDF with a font of its own', async () => {
    const raw = await (await readFile('a.pdf', fixture('vymyshlennyi-akt.pdf'))).rows(0);
    expect(raw.rows.slice(1).map((r) => r.slice(0, 2))).toEqual([['ул. Ерубаева, д. 50/5', 'Караганда'], ['Тәуке хан даңғылы 12', 'Шымкент'], ['15 Abay Avenue, Almaty', null]]);
  });
  it('in three languages, and what only looks like an address is not one', () => {
    const of = (...l: string[]) => addressesIn(l).map((x) => [x.address, x.city]);
    expect(of('Ждём вас: город Алматы, проспект Достык 5А, корпус 2')).toEqual([['проспект Достык 5А, корпус 2', 'Алматы']]);
    expect(of('Кеңсе Астана қаласы, Қабанбай батыр даңғылы, 53 мекенжайында')).toEqual([['Қабанбай батыр даңғылы, 53', 'Астана']]);
    expect(of('Our office is at 221B Baker Street, London')).toEqual([['221B Baker Street', '']]);
    expect(of('адрес: Абая 10, кв. 5, тел. 8 701 000 00 00')).toEqual([['Абая 10, кв. 5', '']]);
    expect(of('Договор № 45 от 12.05.2026 на сумму 100 000 тенге', 'Встреча в 10:30, 5 человек', 'Прошу ответить до 5 мая')).toEqual([]);
    // Two towns in the letter: none of them is chosen for a street without one.
    expect(of('г. Алматы и г. Астана.', 'ул. Сатпаева, 22')).toEqual([['ул. Сатпаева, 22', '']]);
  });
  it('of a mail as it was saved', () => {
    const word = Buffer.from('Адрес: г. Алматы, ул. Гоголя, 1').toString('base64');
    const mail = `From: a@example.invalid\r\nSubject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary="b1"\r\n\r\n--b1\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n${word}\r\n--b1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<script>alert(1)</script><p>x</p>\r\n--b1--\r\n`;
    expect(letterText(utf8(mail)).trim()).toBe('Адрес: г. Алматы, ул. Гоголя, 1');
    const quoted = 'From: a@b.invalid\nContent-Type: text/html; charset="windows-1251"\nContent-Transfer-Encoding: quoted-printable\n\n<style>p{}</style><p>=F3=EB. =C0=E1=E0=FF, 10</p>';
    expect(letterText(utf8(quoted)).trim()).toBe('ул. Абая, 10');
  });
  it('a list and a table are not a letter', () => {
    expect(isProse('Алматы, Абая 10\nАстана, Кенесары 40\n')).toBe(false);
    expect(isProse('a\tb\n1\t2\n')).toBe(false);
    expect(isProse('Добрый день!\nПросим доставить груз.\nСпасибо.')).toBe(true);
  });
  it('a scan and a locked file say what they are', async () => {
    expect(await fault('a.pdf', utf8('%PDF-1.4\n1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj 2 0 obj <</Type/Pages/Kids[3 0 R]>> endobj 3 0 obj <</Type/Page>> endobj'))).toBe('scan');
    expect(await fault('a.pdf', utf8('%PDF-1.4\ntrailer <</Encrypt 5 0 R>>'))).toBe('locked');
  });
  it('words of a document for the search in it', async () => {
    expect((await wordsOf('a.docx', fixture('vymyshlennoe-pismo.docx'))).at(-1)).toBe('Вымысел Б | пр. Достык, 5 | Алматы');
    expect(await wordsOf('a.pdf', fixture('vymyshlennyi-akt.pdf'))).toContain('Акт № 7 (вымышленный)');
  });
});

it('a photo says where it was taken; one that does not know is a row without a place', async () => {
  const book = await readPhotos(['vymyshlennoe-foto.jpg', 'vymyshlennoe-foto-bez-mesta.jpg'].map((name) => ({ name, bytes: fixture(name) })));
  const raw = await book.rows(0);
  expect(raw.at![1]!.map((v) => +v.toFixed(5))).toEqual([76.945, 43.2385]);
  expect(raw.rows[1]).toEqual(['vymyshlennoe-foto.jpg', '2026-05-09T14:30', 850, 135, 'Vymysel 1']);
  expect([raw.at![2], raw.rows[2]!.slice(1)]).toEqual([null, [null, null, null, null]]);
});
