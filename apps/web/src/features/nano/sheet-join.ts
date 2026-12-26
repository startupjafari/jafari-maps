import type { LngLat } from '@jafari/maps';
import type { SheetDict } from '../../i18n/nano-sheet';
import { sameName, tokens } from './own-ask';
import { fold } from './own-find';
import { addressOf, keyOf } from './own-find';
import type { Before, Spot } from './own-store';
import type { Cell } from './own-read';
import { roleOf, type Table, understandTable } from './own-table';

type Key = { title: string; a: (row: number) => string; b: (row: number) => string };
const CODE = /^(?:№|#|no\.?|id|код|code|артикул|бин|иин|инн|sku|номер|нөмір|number|шифр|index|индекс)(?!\p{L})|(?<!\p{L})(?:код[ы]?|id|code|бин|иин|инн|sku)$/iu;
const keyed = (v: Cell) => {
  const s = fold(String(v ?? '')).replace(/[\s\u00A0]+/g, ' ').trim();
  // Excel drops the noughts before a number, a text file does not.
  return /^\d+$/.test(s) ? s.replace(/^0+(?=\d)/, '') : s;
};
/** Columns that both tables have, the likeliest key first. `by`: a column that was named. */
function keysOf(a: Table, b: Table, by: string | null): Key[] {
  const out: Key[] = [];
  const named = (t: Table) => {
    const words = tokens(by ?? '').map((w) => w.w);
    return t.columns.findIndex((c) => words.length > 0 && words.every((w) => tokens(c.title).some((x) => sameName(w, x.w))));
  };
  const put = (i: number, k: number) => out.push({ title: a.columns[i]!.title, a: (r) => keyed(a.cells[r]![i]!), b: (r) => keyed(b.cells[r]![k]!) });
  const byAddress = { title: '', a: (r: number) => (addressOf(a, r).address ? keyOf(addressOf(a, r)) : ''), b: (r: number) => (addressOf(b, r).address ? keyOf(addressOf(b, r)) : '') };
  const addresses = roleOf(a, 'address') >= 0 && roleOf(b, 'address') >= 0;
  if (by) {
    const [i, k] = [named(a), named(b)];
    if (i >= 0 && k >= 0 && !(a.columns[i]!.role === 'address' && b.columns[k]!.role === 'address')) put(i, k);
    else if (addresses && ((i >= 0 && k >= 0) || /адрес|мекен|address/i.test(by))) out.push({ ...byAddress, title: a.columns[roleOf(a, 'address')]!.title });
    return out;
  }
  const pairs = a.columns.flatMap((c, i) => {
    const k = b.columns.findIndex((x) => fold(x.label) === fold(c.label));
    return k >= 0 && c.kind !== 'date' && c.kind !== 'percent' ? [[i, k] as const] : [];
  });
  for (const [i, k] of pairs) if (CODE.test(a.columns[i]!.title)) put(i, k);
  if (addresses) out.push({ ...byAddress, title: a.columns[roleOf(a, 'address')]!.title });
  for (const [i, k] of pairs) if (!CODE.test(a.columns[i]!.title) && a.columns[i]!.kind === 'text') put(i, k);
  return out;
}
const indexOf = (n: number, key: (row: number) => string) => {
  const by = new Map<string, number[]>();
  for (let i = 0; i < n; i++) if (key(i)) by.set(key(i), [...(by.get(key(i)) ?? []), i]);
  return by;
};
/** A key names a row when it does not repeat; the one that does so best and is found in both. */
function bestKey(a: Table, b: Table, by: string | null, both = false): Key | null {
  let best: { key: Key; score: number } | null = null;
  for (const key of keysOf(a, b, by)) {
    const [x, y] = [indexOf(a.cells.length, key.a), indexOf(b.cells.length, key.b)];
    const common = [...x].filter(([k]) => y.has(k)).length;
    const single = (m: Map<string, number[]>, n: number) => [...m.values()].filter((l) => l.length === 1).length / Math.max(1, n);
    const score = (common / Math.max(1, Math.min(x.size, y.size))) * Math[both ? 'min' : 'max'](single(x, a.cells.length), single(y, b.cells.length));
    if (common && (by || (both ? Math.min(single(x, a.cells.length), single(y, b.cells.length)) >= 0.9 : score >= 0.3)) && score > (best?.score ?? 0) + 0.1) best = { key, score };
  }
  return best?.key ?? null;
}
/** Numbers that were read stay numbers, however they were written. */
const plainCell = (t: Table, r: number, c: number): Cell => (t.columns[c]!.kind === 'number' && t.values[r]![c] !== null ? t.values[r]![c]! : t.cells[r]![c]!);
const made = (rows: Cell[][], at: (LngLat | null)[]) => understandTable({ rows, at: [null, ...at], comma: 'decimal', skipped: 0 });

export interface Joined {
  table: Table;
  spots: (Spot | null)[];
  key: string;
  pairs: number;
  /** Rows without a pair, by their numbers in the first and in the second. */
  alone: number[];
  other: number[];
  /** Rows whose key stands more than once in the second table: which of them is meant is not guessed. */
  twice: number[];
}
export function joinTables(a: Before, b: Before, by: string | null): Joined | null {
  const key = bestKey(a.table, b.table, by);
  if (!key) return null;
  const there = indexOf(b.table.cells.length, key.b);
  const rest = b.table.columns.flatMap((c, k) => (a.table.columns.some((x, i) => fold(x.label) === fold(c.label) && a.table.cells.every((r, n) => {
    const m = there.get(key.a(n));
    return m?.length !== 1 || keyed(r[i]!) === keyed(b.table.cells[m[0]!]![k]!);
  })) ? [] : [k]));
  const [alone, twice]: [number[], number[]] = [[], []];
  const met = new Set<string>();
  const spots: (Spot | null)[] = [];
  const rows = a.table.cells.map((r, i) => {
    const m = there.get(key.a(i));
    met.add(key.a(i));
    if (!m) alone.push(i);
    else if (m.length > 1) twice.push(i);
    const one = m?.length === 1 ? m[0]! : null;
    spots.push(a.spots[i] ?? (one === null ? null : (b.spots[one] ?? null)));
    return [...r.map((_, c) => plainCell(a.table, i, c)), ...rest.map((k) => (one === null ? null : plainCell(b.table, one, k)))];
  });
  const other = b.table.cells.flatMap((_, i) => (met.has(key.b(i)) ? [] : [i]));
  const table = made([[...a.table.columns.map((c) => c.title), ...rest.map((k) => b.table.columns[k]!.title)], ...rows], spots.map((s) => s?.at ?? null));
  return { table, spots, key: key.title, pairs: rows.length - alone.length - twice.length, alone, other, twice };
}

export interface Difference {
  table: Table | null;
  spots: (Spot | null)[];
  /** `null`: whole rows were compared. */
  key: string | null;
  added: number;
  removed: number;
  changed: number;
  same: number;
  /** Names of columns that only one of them has. */
  more: string[];
  less: string[];
}
/** `a`: as it was, `b`: as it is. */
export function compareTables(a: Before, b: Before, by: string | null, d: SheetDict['two']): Difference {
  const key = bestKey(a.table, b.table, by, true);
  const pairs = b.table.columns.map((c) => a.table.columns.findIndex((x) => fold(x.label) === fold(c.label)));
  const shared = pairs.flatMap((i, k) => (i >= 0 ? [[i, k] as const] : []));
  const text = (t: Table, r: number, c: number) => String(plainCell(t, r, c) ?? '—');
  // Without a key the whole row is one; the same row twice is counted twice.
  const whole = (t: Table, side: 0 | 1) => (r: number) => shared.map((p) => keyed(plainCell(t, r, p[side]))).join('\n');
  const [was, is] = [indexOf(a.table.cells.length, key ? key.a : whole(a.table, 0)), indexOf(b.table.cells.length, key ? key.b : whole(b.table, 1))];
  const rows: Cell[][] = [];
  const spots: (Spot | null)[] = [];
  const n = { added: 0, removed: 0, changed: 0, same: 0 };
  const add = (r: number) => {
    n.added++;
    rows.push([d.added, null, ...b.table.columns.map((_, k) => plainCell(b.table, r, k))]);
    spots.push(b.spots[r] ?? null);
  };
  const remove = (r: number) => {
    n.removed++;
    rows.push([d.removed, null, ...pairs.map((i) => (i < 0 ? null : plainCell(a.table, r, i)))]);
    spots.push(a.spots[r] ?? null);
  };
  for (let r = 0; r < b.table.cells.length; r++) {
    const k = (key ? key.b : whole(b.table, 1))(r);
    const [mine, theirs] = [is.get(k) ?? [r], was.get(k) ?? []];
    const old = theirs[mine.indexOf(r)];
    if (old === undefined) {
      add(r);
      continue;
    }
    const changes = shared.filter(([i, c]) => keyed(plainCell(a.table, old, i)) !== keyed(plainCell(b.table, r, c))).map(([i, c]) => `${b.table.columns[c]!.label}: ${text(a.table, old, i)} → ${text(b.table, r, c)}`);
    if (!changes.length) {
      n.same++;
      continue;
    }
    n.changed++;
    rows.push([d.changed, changes.join('; '), ...b.table.columns.map((_, c) => plainCell(b.table, r, c))]);
    spots.push(b.spots[r] ?? a.spots[old] ?? null);
  }
  for (let r = 0; r < a.table.cells.length; r++) {
    const k = (key ? key.a : whole(a.table, 0))(r);
    const mine = was.get(k) ?? [r];
    if (mine.indexOf(r) >= (is.get(k)?.length ?? 0)) remove(r);
  }
  return {
    ...n, spots, key: key?.title ?? null,
    table: rows.length ? made([[d.change, d.details, ...b.table.columns.map((c) => c.title)], ...rows], spots.map((s) => s?.at ?? null)) : null,
    more: b.table.columns.filter((_, k) => pairs[k]! < 0).map((c) => c.title),
    less: a.table.columns.filter((_, i) => !pairs.includes(i)).map((c) => c.title),
  };
}
