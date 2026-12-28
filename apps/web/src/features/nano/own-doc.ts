import { ownDict } from '../../i18n/nano-own';
import { settings } from '../../lib/settings';
import { type Book, type Cell, decode, no, type Raw, readFile, scan, starts, unpacker, type Zip } from './own-read';
import { bookOf } from './own-geo';

/* Addresses out of a letter or a document, by rules alone: no model reads it, and what does not look like an address is not one. */

// ------------------------------------------------------------------- Word --
interface Doc {
  lines: string[];
  tables: string[][][];
}
export function docOf(xml: string): Doc {
  const lines: string[] = [];
  const tables: string[][][] = [];
  let [depth, words, taking]: [number, string, boolean] = [0, '', false];
  let table: string[][] = [];
  scan(xml, {
    open(name) {
      if (name === 'tbl' && !depth++) table = [];
      if (depth === 1 && name === 'tr') table.push([]);
      if (depth === 1 && name === 'tc') table.at(-1)?.push('');
      if (name === 't') taking = true;
      if (name === 'tab') words += '\t';
      if (name === 'br' || name === 'cr') words += '\n';
    },
    text: (s) => void (taking && (words += s)),
    close(name) {
      if (name === 't') taking = false;
      if (name === 'tbl') {
        if (!--depth) tables.push(table);
      }
      if (name !== 'p') return;
      const s = words.replace(/[ \t\u00A0]+/g, ' ').trim();
      words = '';
      if (!s) return;
      const row = depth ? table.at(-1) : null;
      if (row?.length) row[row.length - 1] = [row.at(-1), s].filter(Boolean).join(' ');
      else lines.push(...s.split('\n').map((x) => x.trim()).filter(Boolean));
    },
  });
  return { lines, tables };
}
/** Each real table is a sheet, and the addresses of the words are one more. */
export async function readDocx(zip: Zip): Promise<Book> {
  const { lines, tables } = docOf((await zip.text('word/document.xml')) ?? '');
  const real = tables.filter((t) => t.length > 1 && t.some((r) => r.filter(Boolean).length > 1));
  // Two columns without a head are how forms are laid out: their words are read as words.
  const found = letterRaw([...lines, ...tables.filter((t) => !real.includes(t)).flat(2)]);
  const d = ownDict[settings.get().language];
  const sheets = [...real.map((_, i) => d.tableOf(i + 1)), ...(found ? [d.words] : [])];
  if (!sheets.length) no('noaddress');
  return bookOf(sheets, async (i) => (i < real.length ? { rows: real[i]!.map((r) => r.map((c): Cell => c || null)), comma: 'decimal', skipped: 0 } : found!));
}

// ---------------------------------------------------------------- letters --
const latin = (b: Uint8Array) => {
  const out: string[] = [];
  for (let i = 0; i < b.length; i += 8192) out.push(String.fromCharCode(...b.subarray(i, i + 8192)));
  return out.join('');
};
const raw = (s: string) => Uint8Array.from(s, (c) => c.charCodeAt(0));
const inCode = (b: Uint8Array, charset: string) => {
  try {
    return new TextDecoder(charset || 'utf-8').decode(b);
  } catch {
    return decode(b);
  }
};
const NAMED: Record<string, string> = { nbsp: ' ', amp: '&', lt: '<', gt: '>', quot: '"', laquo: '«', raquo: '»', ndash: '–', mdash: '—', apos: "'" };
/** Words of a page of HTML; nothing of it is ever put into this page. */
const stripped = (html: string) =>
  html.replace(/<(style|script|head)\b[\s\S]*?<\/\1\s*>/gi, ' ').replace(/<(?:br|\/p|\/div|\/tr|\/li|\/h\d)\b[^>]*>/gi, '\n').replace(/<[^>]*>/g, ' ').replace(/&(?:#(\d{1,6})|#x([\da-f]{1,5})|(\w{2,6}));/gi, (all, d?: string, h?: string, n?: string) => (n ? (NAMED[n.toLowerCase()] ?? all) : String.fromCodePoint(Math.min(0x10ffff, d ? Number(d) : parseInt(h!, 16)))));

/** The words of a letter as it lies in a file: RFC 5322 and MIME; attachments are not opened. */
export function letterText(bytes: Uint8Array): string {
  const part = (s: string, depth: number): { plain: string; html: string } => {
    const cut = /\r?\n\r?\n/.exec(s);
    const head = (cut ? s.slice(0, cut.index) : s).replace(/\r?\n[ \t]+/g, ' ');
    const body = cut ? s.slice(cut.index + cut[0].length) : '';
    const get = (name: string) => new RegExp(`^${name}:\\s*(.*)$`, 'im').exec(head)?.[1] ?? '';
    const type = get('Content-Type');
    const edge = /boundary="?([^";]+)"?/i.exec(type)?.[1];
    if (edge && depth < 6) {
      const all = body.split(`--${edge}`).slice(1).filter((x) => !x.startsWith('--')).map((x) => part(x.replace(/^\r?\n/, ''), depth + 1));
      return { plain: all.map((x) => x.plain).filter(Boolean).join('\n'), html: all.map((x) => x.html).filter(Boolean).join('\n') };
    }
    if (/attachment/i.test(get('Content-Disposition')) || (type && !/^text\/(?:plain|html)/i.test(type))) return { plain: '', html: '' };
    const how = get('Content-Transfer-Encoding').trim().toLowerCase();
    let data = raw(body);
    if (how === 'base64') {
      try {
        data = raw(atob(body.replace(/[^A-Za-z0-9+/=]/g, '')));
      } catch {
        no('broken');
      }
    } else if (how === 'quoted-printable') data = raw(body.replace(/=\r?\n/g, '').replace(/=([\dA-F]{2})/gi, (_, h: string) => String.fromCharCode(parseInt(h, 16))));
    const text = inCode(data, /charset="?([^";\s]+)/i.exec(type)?.[1] ?? '');
    return /^text\/html/i.test(type) ? { plain: '', html: stripped(text) } : { plain: text, html: '' };
  };
  const all = part(latin(bytes), 0);
  return all.plain.trim() || all.html;
}
export const readLetter = async (bytes: Uint8Array) => readText(letterText(bytes));
export async function readText(text: string): Promise<Book> {
  const found = letterRaw(text.split(/\r?\n/));
  if (!found) return no('noaddress');
  return { sheets: [''], first: 0, rows: async () => found };
}

// -------------------------------------------------------------- addresses --
const NAME = "[\\p{L}\\d][\\p{L}\\d.'’-]*";
const HOUSE = '\\d{1,4}(?:\\s?[-/]\\s?\\d{1,4})?(?:\\s?[а-яa-zәғқңөұүһі](?![\\p{L}]))?(?:\\s*(?:,\\s*)?(?:корп(?:ус|\\.)|к\\.|стр(?:оение|\\.)|блок)\\s*\\d+)?';
const N = '(?:,?\\s*(?:д(?:ом|\\.)|зд(?:ание|\\.)|үй|№|no\\.?|bld\\.?)?\\s*№?\\s*)';
const STREET = 'ул(?:ица|ице|ицы|\\.)|просп(?:ект|екте|екта|\\.)|пр-(?:к)?т\\.?|пр\\.|пер(?:еулок|еулке|\\.)|б(?:ульва|-)ре?\\.?|шоссе|наб(?:ережная|ережной|\\.)|площадь|пл\\.|тракт|проезд|м(?:икрорайон|кр)-?н?\\.?';
const STREET_KK = 'көшесі(?:нің|нде|не)?|көш\\.|даңғылы(?:нда|ның)?|даң\\.|тұйығы|бульвары|шағын\\s*ауданы|ықшам\\s*ауданы|ы\\.а\\.';
const STREET_EN = '[Ss]treet|[Ss]t\\.?|[Aa]venue|[Aa]ve\\.?|[Rr]oad|[Rr]d\\.?|[Bb]oulevard|[Bb]lvd\\.?|[Ll]ane|[Ll]n\\.?|[Dd]rive|[Ss]quare|[Ss]q\\.?|[Hh]ighway|[Ww]ay|[Pp]lace|[Cc]ourt|[Cc]rescent|[Tt]errace';
const START = '(?<![\\p{L}\\p{N}])';
const FORMS: readonly RegExp[] = [
  new RegExp(`${START}(?:${STREET})\\s*[«"“]?\\s*(?:${NAME}\\s+){0,3}${NAME}[»"”]?\\s*${N}${HOUSE}`, 'giu'),
  new RegExp(`${START}(?:\\p{Lu}${NAME}\\s+){1,3}(?:${STREET})\\s*${N}${HOUSE}`, 'gu'),
  new RegExp(`${START}\\p{Lu}${NAME}\\s+(?:${NAME}\\s+){0,2}(?:${STREET_KK})\\s*${N}${HOUSE}`, 'gu'),
  new RegExp(`${START}\\d{1,5}[A-Za-z]?\\s+(?:[A-Z\\d]${NAME}\\s+){1,4}(?:${STREET_EN})(?![\\p{L}])`, 'gu'),
];
/** "Адрес: Абая 10": said to be an address, so no word for a street is needed. */
const SAID = /(?:^|[\s(])(?:адрес(?:у|а|ом)?(?:\s+(?:доставки|объекта|филиала|офиса|склада))?|мекен-?\s?жай(?:ы|ымыз)?|(?:delivery\s+)?address)\s*[:—–-]\s*([^\n;|]{4,160})/giu;
const CITY = new RegExp(`${START}(?:г(?:ород|ор)?\\.?\\s?|с(?:ело)?\\.\\s?|пос(?:[её]лок)?\\.?\\s|город[ае]?\\s)(\\p{Lu}[\\p{L}-]+(?:\\s\\p{Lu}[\\p{L}-]+)?)|${START}(\\p{Lu}[\\p{L}-]+)\\s(?:қ\\.|қаласы(?:нда|ның|на)?(?!\\p{L})|city(?!\\p{L}))`, 'gu');

export interface Mentioned {
  address: string;
  city: string;
  /** The line it stood in, word for word. */
  line: string;
  row: number;
}
export function addressesIn(lines: readonly string[]): Mentioned[] {
  const out: Mentioned[] = [];
  const cities = new Set<string>();
  lines.forEach((full, row) => {
    const line = full.replace(/\s+/g, ' ').trim();
    if (!line) return;
    const here = [...line.matchAll(CITY)].map((m) => ({ name: (m[1] ?? m[2])!, at: m.index! }));
    here.forEach((c) => cities.add(c.name));
    const hits: { text: string; from: number; to: number }[] = [];
    const add = (text: string, from: number) => {
      const clean = text.replace(/[\s,.;]+$/, '').trim();
      const to = from + text.length;
      if (!/\d/.test(clean) || hits.some((h) => from < h.to && to > h.from)) return;
      hits.push({ text: clean, from, to });
    };
    for (const m of line.matchAll(SAID)) {
        // The end of the sentence: a full stop after a number or a word, not after "г." or "ул.".
        const said = m[1]!.replace(/,?\s*(?<!\p{L})(?:тел|телефон|phone|tel|e-?mail|почта)[.:\s].*$/iu, '').replace(/((?:\d|\p{L}{4})\p{L}?)\.\s+\p{Lu}.*$/u, '$1');
      add(said, m.index! + m[0].length - m[1]!.length);
    }
    for (const r of FORMS) for (const m of line.matchAll(r)) add(m[0], m.index!);
    hits.sort((a, b) => a.from - b.from);
    for (const h of hits) {
      const own = [...h.text.matchAll(CITY)].map((m) => (m[1] ?? m[2])!)[0];
      // The nearest town before it in the line, or after it.
      const beside = here.filter((c) => c.at < h.from).at(-1) ?? here.find((c) => c.at >= h.to);
      out.push({ address: h.text, city: own ?? beside?.name ?? '', line: line.length > 220 ? `${line.slice(Math.max(0, h.from - 60), h.from + 160)}…` : line, row });
    }
  });
  // One town in the whole letter is the town of all its addresses; of several none is chosen.
  const only = cities.size === 1 ? [...cities][0]! : null;
  for (const x of out) if (!x.city && only) x.city = only;
  const seen = new Set<string>();
  return out.filter((x) => {
    const key = `${x.address} ${x.city}`.toLowerCase();
    return !seen.has(key) && !!seen.add(key);
  });
}
function letterRaw(lines: readonly string[]): Raw | null {
  const found = addressesIn(lines);
  if (!found.length) return null;
  const d = ownDict[settings.get().language];
  return { rows: [[d.addressHead, d.cityHead, d.lineHead], ...found.map((x): Cell[] => [x.address, x.city || null, x.line])], comma: 'decimal', skipped: 0, note: 'letter' };
}

// ------------------------------------------------------ words of any file --
/** The words of a document for the search in it, paragraph by paragraph. */
export async function wordsOf(name: string, bytes: Uint8Array): Promise<string[]> {
  const clean = (l: readonly string[]) => l.map((s) => s.replace(/\s+/g, ' ').trim()).filter(Boolean);
  if (starts(bytes, 0x25, 0x50, 0x44, 0x46)) return clean((await (await import('./own-pdf')).pdfLines(bytes)));
  if (starts(bytes, 0x50, 0x4b)) {
    const zip = unpacker(bytes);
    const xml = await zip.text('word/document.xml');
    if (xml !== null) {
      const { lines, tables } = docOf(xml);
      return clean([...lines, ...tables.flat().map((r) => r.filter(Boolean).join(' | '))]);
    }
    const book = await readFile(name, bytes);
    const all: string[] = [];
    for (let i = 0; i < Math.min(20, book.sheets.length); i++) all.push(...(await book.rows(i).catch(() => ({ rows: [] as Cell[][] }))).rows.map((r) => r.filter((c) => c !== null).join(' | ')));
    return clean(all);
  }
  if (starts(bytes, 0xd0, 0xcf, 0x11, 0xe0)) no('old');
  const text = /^(?:From|To|Date|Subject|Received|Return-Path|MIME-Version|Message-ID):\s/i.test(decode(bytes.slice(0, 2000)).trimStart()) ? letterText(bytes) : decode(bytes);
  return clean((text.trimStart()[0] === '<' ? stripped(text) : text).split(/\r?\n/));
}
