import type { Language, LngLat } from '@jafari/maps';
import { sheetDict } from '../../i18n/nano-sheet';
import type { Borders, Territory } from '../../lib/statistics';
import { inside, landIn } from './answers';
import { addressOf, keyOf } from './own-find';
import type { Spot } from './own-store';
import { nameOf, roleOf, type Table } from './own-table';

export type Kind = 'twins' | 'blank' | 'wrong' | 'outside';
export interface Remark {
  kind: Kind;
  what: string;
  rows: number[];
}
export interface World {
  lands: readonly Territory[];
  borders: Borders;
}

const same = (v: unknown) => String(v ?? '').toLowerCase().replace(/\s+/g, ' ').trim();
/** Everything in a table that is worth a look; nothing is changed. */
export function checkTable(t: Table, spots: readonly (Spot | null)[], world: World | null, lang: Language): Remark[] {
  const d = sheetDict[lang].check;
  const out: Remark[] = [];
  const groups = (key: (row: number) => string | null) => {
    const by = new Map<string, number[]>();
    t.cells.forEach((_, i) => {
      const k = key(i);
      if (k) by.set(k, [...(by.get(k) ?? []), i]);
    });
    return [...by.values()].filter((g) => g.length > 1);
  };

  const told = new Set<string>();
  const twins = (what: string, list: number[][]) => {
    for (const rows of list) {
      const key = rows.join();
      if (!told.has(key)) out.push({ kind: 'twins', what, rows });
      told.add(key);
    }
  };
  twins(d.twin, groups((i) => t.cells[i]!.map(same).join('\n')));
  const hasAddress = roleOf(t, 'address') >= 0 || roleOf(t, 'city') >= 0;
  if (hasAddress && roleOf(t, 'name') >= 0)
    twins(d.twinPlace, groups((i) => {
      const key = keyOf(addressOf(t, i));
      const name = same(nameOf(t, i));
      return addressOf(t, i).address && name ? `${name}\n${key}` : null;
    }));
  // Two shops in one house are no error, but one point of the file for many names often is.
  if (!hasAddress) twins(d.twinAt, groups((i) => (spots[i]?.sure === 'file' && !spots[i]!.shape ? spots[i]!.at.map((x) => x.toFixed(6)).join() : null)));

  t.columns.forEach((c, k) => {
    const filled = t.cells.filter((r) => r[k] !== null).length;
    const blank = t.cells.flatMap((r, i) => (r[k] === null ? [i] : []));
    if (blank.length && filled >= t.cells.length / 2) out.push({ kind: 'blank', what: d.blank(c.title), rows: blank });
    if (c.kind === 'text') return;
    const bad = t.cells.flatMap((r, i) => (r[k] !== null && t.values[i]![k] === null ? [i] : []));
    if (bad.length) out.push({ kind: 'wrong', what: (c.kind === 'date' ? d.notDate : d.notNumber)(c.title), rows: bad });
    if (c.kind === 'date' || c.plain || c.role) return;
    const vs = t.values.flatMap((r, i) => (r[k] === null ? [] : [{ i, v: r[k]! }]));
    const minus = vs.filter((x) => x.v < 0);
    if (minus.length && minus.length <= vs.length * 0.05) out.push({ kind: 'wrong', what: d.minus(c.title), rows: minus.map((x) => x.i) });
    const middle = vs.map((x) => Math.abs(x.v)).sort((a, b) => a - b)[vs.length >> 1] ?? 0;
    const huge = vs.length >= 8 && middle > 0 ? vs.filter((x) => Math.abs(x.v) > middle * 100) : [];
    if (huge.length && huge.length <= vs.length * 0.05 + 1) out.push({ kind: 'wrong', what: d.huge(c.title), rows: huge.map((x) => x.i) });
  });

  const zero = spots.flatMap((s, i) => (s && Math.abs(s.at[0]) < 1e-6 && Math.abs(s.at[1]) < 1e-6 ? [i] : []));
  if (zero.length) out.push({ kind: 'wrong', what: d.zero, rows: zero });
  if (world) out.push(...outside(t, spots, world, new Set(zero), lang));
  return out;
}

function outside(t: Table, spots: readonly (Spot | null)[], { lands, borders }: World, skip: ReadonlySet<number>, lang: Language): Remark[] {
  const d = sheetDict[lang].check;
  const all = lands.filter((u) => u.level === 'country' && borders[u.code]);
  const boxes = new Map(all.map((u) => {
    const ys = borders[u.code]!.flatMap((p) => p[0]!.map((v) => v[1]));
    return [u.code, [ys.reduce((a, b) => Math.min(a, b), 90), ys.reduce((a, b) => Math.max(a, b), -90)]] as const;
  }));
  const landOf = (p: LngLat) => all.find((u) => p[1] >= boxes.get(u.code)![0]! && p[1] <= boxes.get(u.code)![1]! && inside(p, borders[u.code]!)) ?? null;
  /** The border is simplified: 20 km around a point count as well. */
  const isIn = (p: LngLat, u: Territory) => {
    const [dy, dx] = [20 / 111, 20 / (111 * Math.max(0.1, Math.cos((p[1] * Math.PI) / 180)))];
    return [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7], [-0.7, -0.7]].some(([x, y]) => inside([p[0] + x! * dx, p[1] + y! * dy], borders[u.code]!));
  };
  const column = roleOf(t, 'country');
  const is = spots.map((s, i) => (s && !skip.has(i) ? landOf(s.at) : null));
  const count = new Map<Territory, number>();
  for (const u of is) if (u) count.set(u, (count.get(u) ?? 0) + 1);
  const [main, n] = [...count].sort((a, b) => b[1] - a[1])[0] ?? [];
  const placed = spots.filter((s, i) => s && !skip.has(i)).length;
  const usual = main && n! >= 5 && n! >= placed * 0.7 ? main : null;
  const named = new Map<string, Territory | null>();
  const wrong = new Map<string, number[]>();
  const swapped: number[] = [];
  spots.forEach((s, i) => {
    if (!s || skip.has(i)) return;
    const said = column < 0 ? '' : String(t.cells[i]![column] ?? '');
    if (said && !named.has(said)) named.set(said, landIn(said, all));
    const must = said ? named.get(said) : usual;
    if (!must || !borders[must.code] || isIn(s.at, must)) return;
    const [x, y] = s.at;
    if (Math.abs(x) <= 90 && isIn([y, x], must)) return void swapped.push(i);
    const what = d.outside(is[i]?.names[lang] ?? d.sea, must.names[lang] ?? must.code);
    wrong.set(what, [...(wrong.get(what) ?? []), i]);
  });
  return [...(swapped.length ? [{ kind: 'outside' as const, what: d.swapped, rows: swapped }] : []), ...[...wrong].map(([what, rows]) => ({ kind: 'outside' as const, what, rows }))];
}
