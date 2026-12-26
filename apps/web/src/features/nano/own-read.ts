import type { LngLat } from '@jafari/maps';

/** What a file may not be. Each has its own words in i18n/nano-own.ts. */
export type FileFault = 'big' | 'rows' | 'wide' | 'old' | 'locked' | 'broken' | 'bomb' | 'empty' | 'kind' | 'nopoints';
export class FileProblem extends Error {
  constructor(readonly fault: FileFault) {
    super(fault);
  }
}
const no = (fault: FileFault): never => {
  throw new FileProblem(fault);
};

/** Dates are ISO text, percents are text with the sign: a cell looks as it did in its own program. */
export type Cell = string | number | null;
export interface Raw {
  rows: Cell[][];
  /** One for each row of `rows`, of a file that has places instead of columns with them; the first row is then the header. */
  at?: (LngLat | null)[];
  /** Whether a lone comma is a decimal one, as where columns are divided by `;`. */
  comma: 'decimal' | 'thousands';
  /** Shapes that are not points and were left out. */
  skipped: number;
}
export interface Book {
  sheets: readonly string[];
  /** The first sheet with something on it. */
  first: number;
  rows(sheet: number): Promise<Raw>;
}

export const LIMITS = { bytes: 20 * 1024 * 1024, rows: 20_000, columns: 256, unpacked: 160 * 1024 * 1024 };

const starts = (b: Uint8Array, ...head: number[]) => head.every((v, i) => b[i] === v);
/** `name` only helps where the bytes do not tell. */
export async function readFile(name: string, bytes: Uint8Array): Promise<Book> {
  if (bytes.length > LIMITS.bytes) no('big');
  if (!bytes.length) no('empty');
  // The old container of Microsoft: a workbook of 97–2003, or a new one under a password.
  if (starts(bytes, 0xd0, 0xcf, 0x11, 0xe0)) no(has(bytes, 'EncryptedPackage') ? 'locked' : 'old');
  if (starts(bytes, 0x50, 0x4b)) {
    try {
      return await readXlsx(bytes);
    } catch (e) {
      throw e instanceof FileProblem ? e : new FileProblem('broken');
    }
  }
  if (starts(bytes, 0x25, 0x50, 0x44, 0x46)) no('kind');
  const text = decode(bytes);
  const head = text.trimStart();
  if (head[0] === '<') no('kind');
  if (head[0] === '{' || /\.(geo)?json$/i.test(name)) return one(readGeoJson(head));
  return one(readDelimited(text));
}
const one = (raw: Raw): Book => {
  if (!raw.rows.some((r) => r.some((c) => c !== null))) no('empty');
  return { sheets: [''], first: 0, rows: async () => raw };
};

/** A name in the directory of the container is in UTF-16. */
function has(b: Uint8Array, word: string): boolean {
  const w = [...word].flatMap((c) => [c.charCodeAt(0), 0]);
  for (let i = b.indexOf(w[0]!); i >= 0; i = b.indexOf(w[0]!, i + 1)) if (w.every((v, k) => b[i + k] === v)) return true;
  return false;
}

export function decode(b: Uint8Array): string {
  if (starts(b, 0xff, 0xfe)) return new TextDecoder('utf-16le').decode(b);
  if (starts(b, 0xfe, 0xff)) return new TextDecoder('utf-16be').decode(b);
  const sample = b.subarray(0, 4096);
  if (sample.includes(0)) {
    // UTF-16 without its mark: every other byte of digits, separators and line ends is zero.
    let [even, odd] = [0, 0];
    sample.forEach((v, i) => !v && (i % 2 ? odd++ : even++));
    if (odd > sample.length / 12 && !even) return new TextDecoder('utf-16le').decode(b);
    if (even > sample.length / 12 && !odd) return new TextDecoder('utf-16be').decode(b);
    no('kind');
  }
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(b);
  } catch {
    return new TextDecoder('windows-1251').decode(b);
  }
}

/* ---- text with separators ---- */

function split(text: string, by: string, quotes: boolean, most = Infinity): { rows: string[][]; open: boolean } {
  const rows: string[][] = [];
  let row: string[] = [];
  let i = 0;
  const n = text.length;
  while (i < n && rows.length < most) {
    let value = '';
    if (quotes && text[i] === '"') {
      for (i++; ; ) {
        const q = text.indexOf('"', i);
        if (q < 0) return { rows, open: true };
        value += text.slice(i, q);
        i = q + 1;
        if (text[i] !== '"') break;
        value += '"';
        i++;
      }
    }
    const from = i;
    while (i < n && text[i] !== by && text[i] !== '\n' && text[i] !== '\r') i++;
    row.push(value + text.slice(from, i));
    if (row.length > 4 * LIMITS.columns) no('wide');
    if (text[i] === by) {
      // A separator at the very end still has an empty cell after it.
      if (++i < n) continue;
      row.push('');
    }
    if (text[i] === '\r') i++;
    if (text[i] === '\n') i++;
    if (row.some((c) => c.trim())) rows.push(row);
    if (rows.length > LIMITS.rows + 1) no('rows');
    row = [];
  }
  return { rows, open: false };
}

/** The separator that cuts the first rows into equal numbers of cells. */
function separator(text: string): string {
  let best = { by: ',', score: 0 };
  for (const by of [';', '\t', ',', '|']) {
    const { rows } = split(text.slice(0, 200_000), by, true, 30);
    const widths = rows.map((r) => r.length);
    const usual = [...widths].sort((a, b) => widths.filter((w) => w === b).length - widths.filter((w) => w === a).length || b - a)[0] ?? 1;
    if (usual < 2) continue;
    const score = widths.filter((w) => w === usual).length / widths.length + Math.min(usual, 20) / 100;
    if (score > best.score) best = { by, score };
  }
  return best.by;
}

function readDelimited(whole: string): Raw {
  let text = whole.replace(/^\uFEFF/, '');
  const told = /^sep=(.)\r?\n/i.exec(text);
  if (told) text = text.slice(told[0].length);
  const by = told?.[1] ?? separator(text);
  let read = split(text, by, true);
  // A quote that is never closed is only a sign of inches.
  if (read.open) read = split(text, by, false);
  return { rows: tidy(read.rows.map((r) => r.map((c) => c.trim() || null))), comma: by === ',' ? 'thousands' : 'decimal', skipped: 0 };
}

/** Without the empty cells at the ends. */
function tidy(rows: Cell[][]): Cell[][] {
  for (const r of rows) {
    while (r.length && r[r.length - 1] === null) r.pop();
    if (r.length > LIMITS.columns) no('wide');
  }
  return rows.filter((r) => r.length);
}

/* ---- GeoJSON ---- */

const point = (c: unknown): LngLat | null => {
  const [x, y] = Array.isArray(c) ? (c as unknown[]) : [];
  return typeof x === 'number' && typeof y === 'number' && Math.abs(x) <= 180 && Math.abs(y) <= 90 ? [x, y] : null;
};
function readGeoJson(text: string): Raw {
  let json: unknown;
  try {
    json = JSON.parse(text);
  } catch {
    no('broken');
  }
  const o = json as { type?: string; features?: unknown } | null;
  const features = o?.type === 'FeatureCollection' && Array.isArray(o.features) ? (o.features as unknown[]) : o?.type === 'Feature' ? [o] : o?.type ? [{ geometry: o }] : no('kind');
  const keys = new Map<string, number>();
  const found: { at: LngLat; props: Record<string, unknown> }[] = [];
  let skipped = 0;
  for (const f of features as ({ geometry?: { type?: string; coordinates?: unknown } | null; properties?: unknown } | null)[]) {
    const g = f?.geometry;
    const points = g?.type === 'Point' ? [point(g.coordinates)] : g?.type === 'MultiPoint' && Array.isArray(g.coordinates) ? g.coordinates.map(point) : [];
    const good = points.filter((p) => p !== null);
    if (!good.length) skipped++;
    const props = f?.properties && typeof f.properties === 'object' ? (f.properties as Record<string, unknown>) : {};
    if (good.length) for (const k of Object.keys(props)) if (!keys.has(k)) keys.set(k, keys.size);
    if (keys.size > LIMITS.columns) no('wide');
    for (const at of good) found.push({ at, props });
    if (found.length > LIMITS.rows) no('rows');
  }
  if (!found.length) no('nopoints');
  const cell = (v: unknown): Cell => (typeof v === 'number' && Number.isFinite(v) ? v : typeof v === 'string' ? v.trim() || null : typeof v === 'boolean' ? String(v) : null);
  // A table without columns still has its points.
  const names = keys.size ? [...keys.keys()] : ['№'];
  return { rows: [names, ...found.map((f, i) => (keys.size ? names.map((k) => cell(f.props[k])) : [i + 1]))], at: [null, ...found.map((f) => f.at)], comma: 'decimal', skipped };
}

/* ---- XLSX: a ZIP with XML in it ---- */

interface Entry {
  method: number;
  size: number;
  at: number;
}
function entries(b: Uint8Array): Map<string, Entry> {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let end = b.length - 22;
  const least = Math.max(0, end - 65_535);
  while (end >= least && v.getUint32(end, true) !== 0x06054b50) end--;
  if (end < least) no('broken');
  const count = v.getUint16(end + 10, true);
  let at = v.getUint32(end + 16, true);
  const out = new Map<string, Entry>();
  for (let i = 0; i < count; i++) {
    if (v.getUint32(at, true) !== 0x02014b50) no('broken');
    if (v.getUint16(at + 8, true) & 1) no('locked');
    const [name, extra, note] = [v.getUint16(at + 28, true), v.getUint16(at + 30, true), v.getUint16(at + 32, true)];
    const path = new TextDecoder().decode(b.subarray(at + 46, at + 46 + name));
    out.set(path.replace(/\\/g, '/').replace(/^\//, ''), { method: v.getUint16(at + 10, true), size: v.getUint32(at + 20, true), at: v.getUint32(at + 42, true) });
    at += 46 + name + extra + note;
  }
  return out;
}

/** Unpacks parts of the file, and in all not more than `LIMITS.unpacked`, whatever the file says of its sizes. */
function unpacker(b: Uint8Array) {
  const all = entries(b);
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let left = LIMITS.unpacked;
  return {
    all,
    /** Another sheet has the whole limit again: the first one is no longer kept. */
    renew: () => void (left = LIMITS.unpacked),
    async text(path: string): Promise<string | null> {
      const e = all.get(path);
      if (!e) return null;
      if (v.getUint32(e.at, true) !== 0x04034b50) no('broken');
      const from = e.at + 30 + v.getUint16(e.at + 26, true) + v.getUint16(e.at + 28, true);
      if (from + e.size > b.length) no('broken');
      const packed = b.slice(from, from + e.size);
      if (e.method === 0) {
        if ((left -= packed.length) < 0) no('bomb');
        return new TextDecoder().decode(packed);
      }
      if (e.method !== 8) no('broken');
      const stream = new DecompressionStream('deflate-raw');
      const writer = stream.writable.getWriter();
      // What is wrong with the data is told by the reading side.
      const quiet = () => {};
      writer.write(packed).catch(quiet);
      writer.close().catch(quiet);
      const reader = stream.readable.getReader();
      const words = new TextDecoder();
      const out: string[] = [];
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if ((left -= value.length) < 0) {
          void reader.cancel().catch(quiet);
          no('bomb');
        }
        out.push(words.decode(value, { stream: true }));
      }
      return out.join('') + words.decode();
    },
  };
}

const ENTITIES: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', apos: "'" };
/** Only what XML itself knows: entities of a file are never opened, so they cannot grow. */
const plain = (s: string) =>
  s.includes('&')
    ? s.replace(/&(?:#x([\da-f]{1,6})|#(\d{1,7})|(\w{2,4}));/gi, (all, hex?: string, dec?: string, name?: string) => {
        if (name) return ENTITIES[name] ?? all;
        const code = hex ? parseInt(hex, 16) : Number(dec);
        return code <= 0x10ffff ? String.fromCodePoint(code) : '';
      })
    : s;
/** Excel writes signs that XML does not allow as `_x000D_`. */
const unescapeX = (s: string) => (s.includes('_x') ? s.replace(/_x([\da-f]{4})_/gi, (_, h: string) => String.fromCharCode(parseInt(h, 16))) : s);

interface Taker {
  open(name: string, attr: (key: string) => string | null): void;
  text(s: string): void;
  close(name: string): void;
}
const attributes = new Map<string, RegExp>();
function attribute(key: string): RegExp {
  let r = attributes.get(key);
  if (!r) attributes.set(key, (r = new RegExp(`\\s(?:\\w+:)?${key}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`)));
  return r;
}
/** Goes once over the text and never back. */
function scan(xml: string, to: Taker) {
  const local = (s: string) => s.slice(s.indexOf(':') + 1);
  for (let i = 0; ; ) {
    const lt = xml.indexOf('<', i);
    if (lt < 0) return;
    if (lt > i) to.text(plain(xml.slice(i, lt)));
    const skip = (open: string, close: string) => {
      if (!xml.startsWith(open, lt)) return false;
      const end = xml.indexOf(close, lt + open.length);
      if (end < 0) no('broken');
      if (open === '<![CDATA[') to.text(xml.slice(lt + open.length, end));
      i = end + close.length;
      return true;
    };
    if (skip('<!--', '-->') || skip('<![CDATA[', ']]>') || skip('<?', '?>')) continue;
    if (xml.startsWith('<!', lt)) no('broken');
    let gt = lt + 1;
    for (let c = xml[gt]; c !== '>'; c = xml[++gt]) {
      if (c === undefined) no('broken');
      if (c !== '"' && c !== "'") continue;
      gt = xml.indexOf(c, gt + 1);
      if (gt < 0) no('broken');
    }
    const tag = xml.slice(lt + 1, gt);
    i = gt + 1;
    if (tag[0] === '/') {
      to.close(local(tag.slice(1).trim()));
      continue;
    }
    const name = local(/^[^\s/]+/.exec(tag)?.[0] ?? '');
    to.open(name, (key) => {
      const m = attribute(key).exec(tag);
      return m ? plain(m[1] ?? m[2] ?? '') : null;
    });
    if (tag.endsWith('/')) to.close(name);
  }
}

type Look = 'date' | 'percent' | null;
const DATES = new Set([14, 15, 16, 17, 18, 19, 20, 21, 22, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 45, 46, 47, 50, 51, 52, 53, 54, 55, 56, 57, 58]);
function lookOf(id: number, code: string | undefined): Look {
  if (code === undefined) return DATES.has(id) ? 'date' : id === 9 || id === 10 ? 'percent' : null;
  // Without words in quotes, signs after a backslash, and colours or languages in brackets.
  const bare = code.split(';')[0]!.replace(/"[^"]*"|\\.|_.|\*.|\[(?!h+\]|m+\]|s+\])[^\]]*\]/gi, '');
  return /general/i.test(bare) ? null : /[ymdhs]/i.test(bare) ? 'date' : bare.includes('%') ? 'percent' : null;
}

export function serialDate(n: number, from1904: boolean): string {
  // Excel believes in a 29 February 1900.
  const days = from1904 ? n + 1462 : n < 60 ? n + 1 : n;
  const iso = new Date(Math.round((days - 25_569) * 86_400) * 1000).toISOString();
  if (n < 1) return iso.slice(11, 16);
  return n % 1 ? iso.slice(0, 16) : iso.slice(0, 10);
}

async function readXlsx(b: Uint8Array): Promise<Book> {
  const zip = unpacker(b);
  const main = zip.all.has('xl/workbook.xml') ? 'xl/workbook.xml' : ([...zip.all.keys()].find((p) => /(^|\/)workbook\d*\.xml$/.test(p)) ?? no('kind'));
  const base = main.slice(0, main.lastIndexOf('/') + 1);
  const part = async (path: string, to: Taker) => {
    const xml = await zip.text(path);
    if (xml !== null) scan(xml, to);
    return xml !== null;
  };
  const nothing = () => {};

  const list: { name: string; id: string }[] = [];
  let from1904 = false;
  await part(main, {
    open(name, attr) {
      if (name === 'workbookPr') from1904 = ['1', 'true'].includes(attr('date1904') ?? '');
      if (name === 'sheet' && (attr('state') ?? 'visible') === 'visible') list.push({ name: attr('name') ?? '', id: attr('id') ?? '' });
    },
    text: nothing,
    close: nothing,
  });
  const targets = new Map<string, string>();
  let words = `${base}sharedStrings.xml`;
  let styles = `${base}styles.xml`;
  await part(`${base}_rels/${main.slice(base.length)}.rels`, {
    open(name, attr) {
      if (name !== 'Relationship') return;
      const target = attr('Target') ?? '';
      const path = target[0] === '/' ? target.slice(1) : base + target.replace(/^\.\//, '');
      const type = attr('Type') ?? '';
      if (type.endsWith('/worksheet')) targets.set(attr('Id') ?? '', path);
      if (type.endsWith('/sharedStrings')) words = path;
      if (type.endsWith('/styles')) styles = path;
    },
    text: nothing,
    close: nothing,
  });
  const sheets = list.filter((s) => targets.has(s.id));
  if (!sheets.length) no('broken');

  const shared: string[] = [];
  let [text, inText, sound] = ['', false, 0];
  await part(words, {
    open(name) {
      if (name === 'si') text = '';
      if (name === 'rPh') sound++;
      if (name === 't') inText = !sound;
    },
    text: (s) => void (inText && (text += s)),
    close(name) {
      if (name === 'si') shared.push(unescapeX(text));
      if (name === 'rPh') sound--;
      if (name === 't') inText = false;
    },
  });
  const codes = new Map<number, string>();
  const looks: Look[] = [];
  let inCells = false;
  await part(styles, {
    open(name, attr) {
      if (name === 'numFmt') codes.set(Number(attr('numFmtId')), attr('formatCode') ?? '');
      if (name === 'cellXfs') inCells = true;
      if (name !== 'xf' || !inCells) return;
      const id = Number(attr('numFmtId') ?? 0);
      looks.push(lookOf(id, codes.get(id)));
    },
    text: nothing,
    close: (name) => void (name === 'cellXfs' && (inCells = false)),
  });

  const read = async (n: number): Promise<Raw> => {
    const rows: Cell[][] = [];
    let row: Cell[] = [];
    let [column, type, look, value, taking]: [number, string, Look, string, boolean] = [0, 'n', null, '', false];
    const finish = (): Cell => {
      if (type === 's') return shared[Number(value)]?.trim() || null;
      if (type === 'str' || type === 'inlineStr') return unescapeX(value).trim() || null;
      if (type === 'd') return value.replace(/T00:00(:00(\.0+)?)?Z?$/, '') || null;
      if (type === 'b') return value === '1' ? 'TRUE' : 'FALSE';
      const v = value.trim() === '' ? NaN : Number(value);
      if (type === 'e' || !Number.isFinite(v)) return null;
      // Beyond the year 9999 there are no dates.
      if (look === 'date') return v >= 0 && v < 2_958_466 ? serialDate(v, from1904) : v;
      return look === 'percent' ? `${Number((v * 100).toPrecision(12))}%` : v;
    };
    const there = await part(targets.get(sheets[n]!.id)!, {
      open(name, attr) {
        if (name === 'row') [row, column] = [[], 0];
        else if (name === 'c') {
          const letters = /^[A-Z]{1,3}/.exec(attr('r') ?? '')?.[0];
          if (letters) column = [...letters].reduce((s, c) => s * 26 + c.charCodeAt(0) - 64, 0) - 1;
          [type, look, value] = [attr('t') ?? 'n', looks[Number(attr('s') ?? 0)] ?? null, ''];
        } else if (name === 'v' || (name === 't' && type === 'inlineStr')) taking = true;
        else if (name === 'rPh') type = 'sound';
      },
      text: (s) => void (taking && (value += s)),
      close(name) {
        if (name === 'v' || name === 't') taking = false;
        else if (name === 'rPh') type = 'inlineStr';
        else if (name === 'c') {
          const cell = finish();
          if (cell !== null) {
            if (column >= LIMITS.columns) no('wide');
            while (row.length < column) row.push(null);
            row[column] = cell;
          }
          column++;
        } else if (name === 'row' && row.length) {
          rows.push(row);
          if (rows.length > LIMITS.rows + 1) no('rows');
        }
      },
    });
    if (!there) no('broken');
    return { rows: tidy(rows), comma: 'decimal', skipped: 0 };
  };

  for (let i = 0; i < sheets.length; i++) {
    const raw = await read(i);
    if (!raw.rows.length) continue;
    return {
      sheets: sheets.map((s) => s.name),
      first: i,
      async rows(n) {
        if (n === i) return raw;
        zip.renew();
        try {
          return await read(n);
        } catch (e) {
          throw e instanceof FileProblem ? e : new FileProblem('broken');
        }
      },
    };
  }
  return no('empty');
}
