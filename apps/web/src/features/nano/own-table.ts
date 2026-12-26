import type { LngLat } from '@jafari/maps';
import type { Cell, Raw } from './own-read';

export type Kind = 'number' | 'percent' | 'date' | 'text';
export type Role = 'name' | 'address' | 'city' | 'region' | 'country' | 'lat' | 'lon' | 'pair' | null;
export interface Column {
  /** As in the file. */
  title: string;
  /** Without the unit. */
  label: string;
  unit: string;
  /** "млн ₸" in the header: a cell of 5 means 5 000 000. */
  scale: number;
  kind: Kind;
  role: Role;
  /** Years and numbers in a list: they are neither summed nor grouped by thousands. */
  plain: boolean;
  digits: number;
}
export interface Table {
  columns: readonly Column[];
  /** As in the file, for the card and for the export. */
  cells: readonly (readonly Cell[])[];
  /** The same as numbers: of numbers, percents and dates (ms); `null` where there is none. */
  values: readonly (readonly (number | null)[])[];
  /** Places that stand in the file itself. */
  at: readonly (LngLat | null)[];
  /** Rows "Итого" that were left out, so that nothing is counted twice. */
  totals: number;
  skipped: number;
}

const SPACES = /[\s\u00A0\u202F\u2007\u2009'’]/g;
/** What may stand beside a number. */
const MONEY = /^(?:[₸$€₽£¥₺₴]|kzt|usd|eur|rub|cny|тг|тенге|теңге|руб|рублей|сом|сум|шт|дана|pcs|чел|адам|км|м²|м2|кв\.?м|кг|km|m²|kg)\.?$/i;
const TIMES: readonly [RegExp, number][] = [
  [/^(?:тыс\p{L}*|мың\p{L}*|k|thousands?|тыщ\p{L}*)\.?$/iu, 1e3],
  [/^(?:млн|миллион\p{L}*|mln|mio|m|millions?)\.?$/iu, 1e6],
  [/^(?:млрд|миллиард\p{L}*|bn|billions?|b)\.?$/iu, 1e9],
];
export const timesOf = (word: string) => TIMES.find(([r]) => r.test(word))?.[1] ?? null;

export interface Num {
  value: number;
  percent: boolean;
  /** `1,234`: it is for the column to say what the comma is. */
  unsure?: string;
}
/** A number as people write it: `1 234,56 ₸`, `1,234.56`, `(15)`, `12 %`, `5 млн`. */
export function parseNumber(cell: Cell, comma: Raw['comma'] = 'decimal'): Num | null {
  if (typeof cell === 'number') return { value: cell, percent: false };
  if (!cell || cell.length > 40) return null;
  const m = /^(\(?)\s*(\p{Sc}|\p{L}{2,3}(?=\s))?\s*([-−–+]?)\s*(\p{Sc})?\s*(\d[\d\s\u00A0\u202F\u2007\u2009'’.,]*)(\)?)\s*(.*)$/u.exec(cell.trim());
  if (!m || (m[2] && !MONEY.test(m[2])) || !!m[1] !== !!m[6]) return null;
  let times = 1;
  let percent = false;
  for (const w of m[7]!.split(/[\s\u00A0\u202F]+/).filter(Boolean)) {
    const t = timesOf(w);
    if (t) times *= t;
    else if (w === '%') percent = true;
    else if (!MONEY.test(w)) return null;
  }
  // Digits in groups that are not of three are a phone or a card, not a number.
  const groups = m[5]!.trim().split(/[\s\u00A0\u202F\u2007\u2009'’]+/);
  if (groups.length > 1 && !groups.slice(1).every((g, i, a) => (i === a.length - 1 ? /^\d{3}(?:[.,]\d*)?$/ : /^\d{3}$/).test(g))) return null;
  let s = m[5]!.replace(SPACES, '').replace(/[.,]$/, '');
  const [commas, dots] = [s.split(',').length - 1, s.split('.').length - 1];
  let unsure: string | undefined;
  if (commas && dots) s = s.lastIndexOf(',') > s.lastIndexOf('.') ? s.replace(/\./g, '').replace(',', '.') : s.replace(/,/g, '');
  else if (commas > 1) s = /^\d{1,3}(,\d{3})+$/.test(s) ? s.replace(/,/g, '') : 'x';
  else if (dots > 1) s = /^\d{1,3}(\.\d{3})+$/.test(s) ? s.replace(/\./g, '') : 'x';
  else if (commas) {
    if (/^[1-9]\d{0,2},\d{3}$/.test(s)) unsure = s;
    s = unsure && comma === 'thousands' ? s.replace(',', '') : s.replace(',', '.');
  }
  // An identifier: a leading zero, or more digits than a number can hold.
  if (/^0\d/.test(s) || s.replace(/\D/g, '').length > 15) return null;
  const value = Number(s) * times * (m[1] || /[-−–]/.test(m[3]!) ? -1 : 1);
  return Number.isFinite(value) ? { value, percent, unsure } : null;
}

export function parseDate(cell: Cell): number | null {
  if (typeof cell !== 'string') return null;
  let m = /^(\d{4})-(\d{1,2})-(\d{1,2})(?:[T ](\d{1,2}):(\d{2})(?::\d{2}(?:\.\d+)?)?Z?)?$/.exec(cell);
  let [y, mo, d] = m ? [m[1], m[2], m[3]] : [];
  if (!m) {
    m = /^(\d{1,2})[./-](\d{1,2})[./-](\d{4})(?:,? (\d{1,2}):(\d{2})(?::\d{2})?)?$/.exec(cell);
    if (!m) return null;
    [d, mo, y] = [m[1], m[2], m[3]];
    // The day stands first, unless it cannot.
    if (Number(mo) > 12) [d, mo] = [mo, d];
  }
  const ms = Date.UTC(Number(y), Number(mo) - 1, Number(d), Number(m[4] ?? 0), Number(m[5] ?? 0));
  const back = new Date(ms);
  return back.getUTCMonth() === Number(mo) - 1 && back.getUTCDate() === Number(d) ? ms : null;
}

/** 43.25, `43,25`, `43°15'20"N`. */
function degree(cell: Cell): number | null {
  if (typeof cell === 'number') return cell;
  const s = cell?.trim() ?? '';
  if (/^[-−]?\d{1,3}(?:[.,]\d+)?°?$/.test(s)) return Number(s.replace('−', '-').replace(',', '.').replace('°', ''));
  const m = /^(\d{1,3})°\s*(?:(\d{1,2}(?:[.,]\d+)?)['′]\s*)?(?:(\d{1,2}(?:[.,]\d+)?)["″]\s*)?([NSEWСЮВЗ])?$/i.exec(s);
  if (!m) return null;
  const v = [m[1], m[2], m[3]].reduce((sum, x, i) => sum + Number((x ?? '0').replace(',', '.')) / 60 ** i, 0);
  return /[SWЮЗ]/i.test(m[4] ?? '') ? -v : v;
}
/** Nobody has a shop at 0, 0: an empty cell became it. */
const place = (lat: number | null, lon: number | null): LngLat | null => (lat === null || lon === null || Math.abs(lat) > 90 || Math.abs(lon) > 180 || (!lat && !lon) ? null : [lon, lat]);
export function parsePair(cell: Cell): LngLat | null {
  if (typeof cell !== 'string') return null;
  const wkt = /^POINT\s*\(\s*(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)\s*\)$/i.exec(cell);
  if (wkt) return place(Number(wkt[2]), Number(wkt[1]));
  const m = /^[([]?\s*(-?\d{1,3}\.\d+)\s*[,;\s]\s*(-?\d{1,3}\.\d+)\s*[)\]]?$/.exec(cell) ?? /^[([]?\s*(-?\d{1,3},\d+)\s*[;\s]\s*(-?\d{1,3},\d+)\s*[)\]]?$/.exec(cell);
  if (m) {
    const [a, b] = [degree(m[1]!), degree(m[2]!)];
    // Latitude comes first unless it is none.
    return place(a, b) ?? place(b, a);
  }
  const parts = /^(.+?[NSСЮ])[,;\s]+(.+[EWВЗ])$/i.exec(cell);
  return parts ? place(degree(parts[1]!), degree(parts[2]!)) : null;
}

const ROLES: readonly [Exclude<Role, null | 'pair'>, RegExp][] = [
  ['lat', /^(?:lat|latitude|широта|ендік|ендiк)(?![\p{L}])|\((?:lat|широта)\)/iu],
  ['lon', /^(?:lon|lng|long|longitude|долгота|бойлық)(?![\p{L}])|\((?:lon|lng|долгота)\)/iu],
  ['address', /адрес|мекен-?\s?жай|address|^улица|^көше|^street/i],
  ['city', /город|қала|\bcity|\btown|насел[её]н|нас\.\s?п|елді мекен|municipality/i],
  ['region', /област|облыс|регион|аймақ|^район|^аудан|region|\bstate\b|province|oblast/i],
  ['country', /стран|мемлекет|^ел$|country/i],
  ['name', /назван|наимен|атауы?|^аты$|^имя|\bname|title|филиал|магазин|дүкен|объект|нысан|точка|офис|кеңсе|кеңсесі|склад|қойма|branch|store|shop|office|site/i],
];
const LISTED = /^(?:№|n|no|#|номер|нөмір|id|код|code|index|индекс|zip|postcode|тел|phone|телефон|моб|бин|иин|инн|bin|iin|sku|артикул)(?![\p{L}])|телефон|phone|индекс/iu;
const YEAR = /^(?:год|жыл|жылы|year)(?![\p{L}])/iu;
const TOTAL = /^(?:итого|всего|барлығы|жиыны|жалпы|(?:grand )?total|sum)(?![\p{L}])/iu;

function describe(title: string): Pick<Column, 'title' | 'label' | 'unit' | 'scale'> {
  // "Выручка, млн ₸", "Profit (USD)", "Доля, %".
  const m = /^(.*?)(?:\s*[,(/]\s*([^,(/)]{1,16})\)?)$/.exec(title);
  const words = m?.[2]!.trim().split(/\s+/) ?? [];
  const isUnit = words.length > 0 && words.every((w) => w === '%' || MONEY.test(w) || timesOf(w) !== null || /^га|ha|т|t$/i.test(w));
  return isUnit && m![1]!.trim()
    ? { title, label: m![1]!.trim(), unit: words.join('\u00A0'), scale: words.reduce((s, w) => s * (timesOf(w) ?? 1), 1) }
    : { title, label: title, unit: '', scale: 1 };
}

/** Finds the header, the kinds of the columns and what they are about. */
export function understandTable(raw: Raw): Table {
  let { rows } = raw;
  let at = raw.at ?? null;
  const looksLikeText = (c: Cell) => typeof c === 'string' && !parseNumber(c) && parseDate(c) === null && !parsePair(c);
  const filled = (r: readonly Cell[]) => r.filter((c) => c !== null).length;
  let head = 0;
  if (!at) {
    // A title over the table has one or two cells; the header has as many as the rows below it.
    const widths = rows.slice(0, 30).map(filled).sort((a, b) => a - b);
    const usual = widths[Math.floor(widths.length / 2)] ?? 1;
    const i = rows.slice(0, 15).findIndex((r) => filled(r) >= Math.max(1, usual * 0.6) && r.every((c) => c === null || looksLikeText(c)));
    head = i;
    // A list of addresses without a header begins with an address.
    if (usual === 1 && i >= 0 && !ROLES.some(([, r]) => r.test(String(rows[i]![0])))) head = -1;
    // "Алматы | Абая 10": a house number is not a part of a header when all the rows below are words as well.
    const top = head >= 0 ? rows[head]! : [];
    if (top.some((c) => /\d/.test(String(c ?? '').replace(/(?:19|20)\d\d/g, ''))) && !top.some((c) => ROLES.some(([, r]) => r.test(String(c ?? '')))) && rows.slice(head + 1, head + 6).every((r) => r.every((c) => c === null || looksLikeText(c)))) head = -1;
  }
  const width = rows.reduce((w, r) => Math.max(w, r.length), 0);
  const names = head >= 0 ? rows[head]! : [];
  rows = rows.slice(head + 1);
  at = at?.slice(head + 1) ?? null;

  const first = (r: readonly Cell[]) => r.find((c) => c !== null);
  const isTotal = rows.map((r) => TOTAL.test(String(first(r) ?? '')));
  // Only at the end: a shop may be called "Total".
  let last = rows.length;
  while (last > 0 && isTotal[last - 1]) last--;
  const totals = rows.length - last;
  rows = rows.slice(0, last);
  at = at?.slice(0, last) ?? null;

  const used = new Set<string>();
  const columns: Column[] = [];
  const values: (number | null)[][] = rows.map(() => []);
  const cells: Cell[][] = rows.map(() => []);
  for (let c = 0; c < width; c++) {
    const list = rows.map((r) => r[c] ?? null);
    const some = list.filter((v) => v !== null);
    if (!some.length) continue;
    // Without a name it is called by its letter, as in a spreadsheet.
    const given = String(names[c] ?? '').replace(/\s+/g, ' ').trim() || `(${c > 25 ? String.fromCharCode(64 + Math.floor(c / 26)) : ''}${String.fromCharCode(65 + (c % 26))})`;
    let title = given;
    for (let n = 2; used.has(title); n++) title = `${given} (${n})`;
    used.add(title);
    const most = (n: number) => n >= some.length * 0.8;
    // One cell that can only be read one way speaks for its whole column.
    let nums = list.map((v) => parseNumber(v, raw.comma));
    if (nums.some((n) => n?.unsure)) {
      const decimal = list.some((v) => typeof v === 'string' && /^\D*\d+,(?:\d{1,2}|\d{4,})\D*$/.test(v.replace(SPACES, '')));
      const thousands = list.some((v) => typeof v === 'string' && /,\d{3}[.,]\d/.test(v));
      if (decimal || thousands) nums = list.map((v) => parseNumber(v, decimal ? 'decimal' : 'thousands'));
    }
    const dates = list.map(parseDate);
    const kind: Kind =
      LISTED.test(title) ? 'text' : most(dates.filter((d) => d !== null).length) ? 'date' : !most(nums.filter((n) => n).length) ? 'text' : nums.some((n) => n?.percent) ? 'percent' : 'number';
    const vs = kind === 'text' ? list.map(() => null) : kind === 'date' ? dates : nums.map((n) => n?.value ?? null);
    const about = describe(title);
    const digits = kind === 'text' || kind === 'date' ? 0 : Math.min(2, Math.max(0, ...vs.slice(0, 2000).map((v) => (v === null ? 0 : (/\.(\d+)$/.exec(String(v))?.[1]!.length ?? 0)))));
    const role = kind === 'date' ? null : (ROLES.find(([, r]) => r.test(title))?.[0] ?? null);
    columns.push({ ...about, unit: about.unit || (kind === 'percent' ? '%' : ''), kind, role, plain: YEAR.test(title) && kind === 'number', digits });
    list.forEach((v, i) => {
      cells[i]!.push(v);
      values[i]!.push(vs[i]!);
    });
  }

  const col = (role: Role) => columns.findIndex((c) => c.role === role);
  const keepOne = (role: Role) => columns.forEach((c, i) => c.role === role && i !== col(role) && (c.role = null));
  for (const r of ['lat', 'lon', 'address', 'city', 'region', 'country', 'name'] as const) {
    // "Филиалов в городе: 5" is a number, not a town.
    if (r !== 'lat' && r !== 'lon') for (const c of columns) if (c.role === r && c.kind !== 'text') c.role = null;
    keepOne(r);
  }
  let found = at;
  if (!found) {
    let [lat, lon] = [col('lat'), col('lon')];
    if (lat < 0 || lon < 0) {
      const named = (r: RegExp) => columns.findIndex((c) => r.test(c.title.trim()) && c.kind === 'number');
      const [x, y] = [named(/^x$|coord_?x/i), named(/^y$|coord_?y/i)];
      if (x >= 0 && y >= 0) [lat, lon] = [y, x];
    }
    if (lat >= 0 && lon >= 0) {
      const read = cells.map((r) => place(degree(r[lat]!), degree(r[lon]!)));
      if (read.filter(Boolean).length >= read.length / 2 || columns[lat]!.role === 'lat') {
        found = read;
        [columns[lat]!.role, columns[lon]!.role] = ['lat', 'lon'];
      }
    }
    if (!found)
      columns.some((c, i) => {
        const read = cells.map((r) => parsePair(r[i]!));
        if (read.filter(Boolean).length < Math.max(1, read.length / 2)) return false;
        [found, c.role, c.kind] = [read, 'pair', 'text'];
        return true;
      });
  }
  for (const c of columns) if ((c.role === 'lat' || c.role === 'lon') && !found) c.role = null;

  const texts = columns.flatMap((c, i) => (c.kind === 'text' && !c.role && !LISTED.test(c.title) ? [i] : []));
  // A single column of words can only be the address.
  if (!found && col('address') < 0 && col('city') < 0 && columns.filter((c) => c.kind === 'text').length === 1) {
    const only = columns.find((c) => c.kind === 'text')!;
    if (!LISTED.test(only.title)) only.role = 'address';
  }
  if (col('name') < 0) {
    const different = texts.find((i) => columns[i]!.role === null && new Set(cells.map((r) => r[i])).size > cells.length * 0.7);
    if (different !== undefined) columns[different]!.role = 'name';
  }
  return { columns, cells, values, at: found ?? rows.map(() => null), totals, skipped: raw.skipped };
}

export const roleOf = (t: Table, role: Role) => t.columns.findIndex((c) => c.role === role);
/** What can be compared, summed and coloured. */
export const measures = (t: Table) => t.columns.flatMap((c, i) => ((c.kind === 'number' || c.kind === 'percent') && c.role !== 'lat' && c.role !== 'lon' ? [i] : []));
/** What a row is called. */
export function nameOf(t: Table, row: number): string {
  for (const role of ['name', 'address', 'city'] as const) {
    const c = roleOf(t, role);
    const v = c >= 0 ? t.cells[row]?.[c] : null;
    if (v !== null && v !== undefined) return String(v);
  }
  return String(t.cells[row]?.find((v) => v !== null) ?? '');
}

/* ---- export ---- */

/** A cell that a spreadsheet would run as a formula is kept as text. Numbers stay numbers. */
const safe = (v: string) => (/^[\s\uFEFF]*[=+\-@\t\r]/.test(v) && !/^-?\d[\d\s\u00A0]*(?:[.,]\d+)?\s*%?$/.test(v) ? `'${v}` : v);
export function toCsv(head: readonly string[], rows: readonly (readonly Cell[])[], by: ',' | ';'): string {
  const cell = (v: Cell) => {
    const s = typeof v === 'number' ? (by === ';' ? String(v).replace('.', ',') : String(v)) : safe(v ?? '');
    return s.includes(by) || /["\r\n\t]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
  };
  // The mark tells Excel that it is UTF-8.
  return `\uFEFF${[head, ...rows].map((r) => r.map(cell).join(by)).join('\r\n')}\r\n`;
}
