import type { Language, LngLat } from '@jafari/maps';
import { ownDict } from '../../i18n/nano-own';
import { date, num } from '../../i18n/plural';
import { datasets } from '../../lib/data';
import { boundsOf, centreFor, haversine, zoomFor } from '../../lib/geo';
import { isPhone } from '../../lib/media';
import { mapArea, mapState } from '../../map/controller';
import { find, type Place } from './facts';
import { type Aggregate, type Condition, type Query, type Read, readQuery, sameName } from './own-ask';
import { townNamed } from './own-find';
import { own, type Spot } from './own-store';
import { panelRoom, taken } from './room';
import { type Column, measures, nameOf, roleOf, type Table } from './own-table';
import { nano } from './store';
import type { Answer, Doing, Reader } from './turns';

/** A value of a column as it is said. */
export function say(c: Column, v: number | null, lang: Language, digits = c.digits): string {
  if (v === null) return ownDict[lang].noNumber;
  // A date in a table has no time zone.
  if (c.kind === 'date') return date(lang, v + new Date(v).getTimezoneOffset() * 60_000);
  if (c.plain) return String(v);
  const n = num(lang, v, digits);
  return c.unit ? `${n}\u00A0${c.unit}` : n;
}

let framing: ReturnType<typeof setTimeout> | undefined;
/** Flies so that all points stand above the words, once these have their size. */
export function frameRows(points: readonly LngLat[]) {
  const { map } = mapState.get();
  const box = boundsOf(points);
  if (!map || !box) return;
  clearTimeout(framing);
  framing = setTimeout(() => {
    // The next request may have begun its own flight.
    if (!['idle', 'done'].includes(nano.get().phase)) return;
    const { width, height, bottom: end } = mapArea();
    const phone = isPhone();
    const [top, side] = [phone ? 70 : 100, phone ? 36 : Math.max(56, width * 0.08)];
    // The plate of the file stands on the left, the line below.
    const left = panelRoom();
    const words = document.querySelector('.nano__body')?.getBoundingClientRect().top;
    // A strip is left for the points however long the words are.
    const bottom = Math.min(height - top - (phone ? 72 : 120), words === undefined ? 24 : end - words + 24);
    const zoom = Math.max(1, Math.min(13, zoomFor(box, width - left - 2 * side, height - top - bottom)));
    // The map turns about its middle, or above it where the words of a show have moved it. After a show it may still lean: here it lies flat.
    const middle = top + (height - top - bottom) / 2 - (height - taken.bottom) / 2;
    const aside = (left - taken.left) / 2;
    map.flyTo({ center: centreFor([(box[0] + box[2]) / 2, (box[1] + box[3]) / 2], zoom, 0, [aside, middle]), zoom, pitch: 0, bearing: 0 });
  }, 60);
}

export function calculate(how: Aggregate, list: readonly number[]): number {
  const sorted = how === 'median' ? [...list].sort((a, b) => a - b) : [];
  const half = sorted.length >> 1;
  if (how === 'median') return sorted.length % 2 ? sorted[half]! : (sorted[half - 1]! + sorted[half]!) / 2;
  const sum = list.reduce((a, b) => a + b, 0);
  return how === 'sum' ? sum : how === 'avg' ? sum / list.length : list.reduce((a, b) => (how === 'min' ? Math.min(a, b) : Math.max(a, b)));
}

const meets = { lt: (a: number, b: number) => a < b, le: (a: number, b: number) => a <= b, gt: (a: number, b: number) => a > b, ge: (a: number, b: number) => a >= b, eq: (a: number, b: number) => a === b };
export function fits(t: Table, row: number, c: Condition, average: number): boolean {
  const v = t.values[row]![c.column]!;
  if (v === null) return false;
  if (typeof c.value !== 'object') return meets[c.than](v, c.value === 'average' ? average : c.value);
  const other = t.values[row]![c.value.column]!;
  return other !== null && meets[c.than](v * t.columns[c.column]!.scale, other * t.columns[c.value.column]!.scale);
}
const averageOf = (t: Table, rows: readonly number[], column: number) => calculate('avg', rows.map((i) => t.values[i]![column]!).filter((v) => v !== null));

export interface Result {
  answer: Answer;
  /** What stays on the map. */
  rows: readonly number[] | null;
  /** Colours of the points. */
  value?: number;
  /** To be flown over one after another. */
  tour?: readonly number[];
}
const MOST_ROWS = 100;

/** The rows that fit what is asked, and the same in words. `blind`: rows without the number that is compared. */
export function choose(q: Query, t: Table, spots: readonly (Spot | null)[], base: readonly number[], centre: { at: LngLat; name: string } | null, lang: Language): { rows: readonly number[]; said: string; blind: number } {
  const { a } = ownDict[lang];
  let rows = base;
  const what: string[] = [];
  for (const v of q.values) {
    rows = rows.filter((i) => v.values.includes(String(t.cells[i]![v.column] ?? '')));
    what.push(a.is(t.columns[v.column]!.label, v.values.join(', ')));
  }
  if (centre && q.near) {
    rows = rows.filter((i) => spots[i] && haversine(centre.at, spots[i]!.at) <= q.near!.km * 1000);
    what.push(a.near(num(lang, q.near.km, 1), centre.name));
  }
  const before = rows;
  for (const c of q.conditions) {
    const col = t.columns[c.column]!;
    const average = c.value === 'average' ? averageOf(t, before, c.column) : 0;
    rows = rows.filter((i) => fits(t, i, c, average));
    const other = typeof c.value === 'object' ? `«${t.columns[c.value.column]!.label}»` : c.value === 'average' ? `${a.avg.toLowerCase()} (${say(col, average, lang, Math.max(1, col.digits))})` : say(col, c.value, lang, Math.max(2, col.digits));
    what.push(`«${col.label}» ${a.than[c.than]} ${other}`);
  }
  const blind = q.conditions.length ? before.filter((i) => q.conditions.some((c) => t.values[i]![c.column] === null || (typeof c.value === 'object' && t.values[i]![c.value.column] === null))).length : 0;
  return { rows, said: what.join(a.and), blind };
}

/** Counts what was asked. `centre`: where `query.near` is. */
export function answerOf(q: Query, t: Table, spots: readonly (Spot | null)[], base: readonly number[], centre: { at: LngLat; name: string } | null, lang: Language, file: string): Result {
  const d = ownDict[lang];
  const { a } = d;
  const n = (v: number) => num(lang, v);
  const op = q.operation;
  const { rows, said, blind } = choose(q, t, spots, base, centre, lang);
  const note = a.file(file);
  const extra = (list: readonly number[]) =>
    [blind && a.without(n(blind)), q.near && spots.some((s) => !s) && a.unknownDistance, list.some((i) => !spots[i]) && a.offMap(n(list.filter((i) => !spots[i]).length)), list.some((i) => spots[i]?.sure === 'rough') && a.roughIn(n(list.filter((i) => spots[i]?.sure === 'rough').length))].filter(Boolean).join(' ');
  const text = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(' ');
  const place = (i: number): Place | undefined => (spots[i] ? { name: nameOf(t, i), at: spots[i]!.at, class: 'place', bounds: null, land: null } : undefined);
  const lines = (list: readonly number[], columns: readonly number[]) =>
    list.slice(0, MOST_ROWS).map((i) => ({ name: nameOf(t, i), value: columns.map((c) => say(t.columns[c]!, t.values[i]![c]!, lang)).join(' / '), place: place(i) }));

  if (op.do === 'all') return { answer: { title: a.everything, text: text(a.everythingText(d.rows(t.cells.length)), extra(rows)), note }, rows: null };
  if (op.do === 'paint') {
    const some = rows.filter((i) => t.values[i]![op.column] !== null).sort((x, y) => t.values[y]![op.column]! - t.values[x]![op.column]!);
    return { answer: { title: t.columns[op.column]!.label, text: text(some.length > 0 && a.first(nameOf(t, some[0]!), say(t.columns[op.column]!, t.values[some[0]!]![op.column]!, lang)), extra(rows)), rows: lines(some, [op.column]), note }, rows: null, value: op.column };
  }
  if (!rows.length) return { answer: { title: a.nothing, text: text(a.nothingText(said), blind > 0 && a.without(n(blind)), q.near && spots.some((s) => !s) && a.unknownDistance), note }, rows: null };

  const which = said && a.fits(said);
  if (op.do === 'filter' || op.do === 'count') {
    const columns = q.conditions.flatMap((c) => [c.column, ...(typeof c.value === 'object' ? [c.value.column] : [])]);
    const shown = columns.length ? [...new Set(columns)] : measures(t).filter((c) => !t.columns[c]!.plain).slice(0, 1);
    const main = shown[0];
    const list = main === undefined ? rows : [...rows].sort((x, y) => (t.values[y]![main] ?? -Infinity) - (t.values[x]![main] ?? -Infinity));
    return { answer: { title: a.of(rows.length, base.length), text: text(which, extra(rows)), rows: lines(list, shown), note }, rows, value: q.conditions[0]?.column };
  }
  const col = op.column === null ? null : t.columns[op.column]!;
  const counted = op.column === null ? rows : rows.filter((i) => t.values[i]![op.column!] !== null);
  const missing = rows.length - counted.length;
  if (!counted.length) return { answer: { title: a.nothing, text: text(which, a.without(n(missing))), note }, rows };
  if (op.do === 'top') {
    const list = [...counted].sort((x, y) => (t.values[x]![op.column]! - t.values[y]![op.column]!) * (op.low ? 1 : -1)).slice(0, op.n);
    const first = list[0]!;
    return {
      answer: { title: (op.low ? a.bottom : a.top)(n(list.length), col!.label), text: text(a.first(nameOf(t, first), say(col!, t.values[first]![op.column]!, lang)), which, missing > 0 && a.without(n(missing)), extra(list)), rows: lines(list, [op.column]), note },
      rows: list,
      value: op.column,
      tour: list.filter((i) => spots[i]).slice(0, 5),
    };
  }
  const digits = (v: number, how: Aggregate) => (how === 'avg' || how === 'median' ? Math.max(col!.digits, Math.abs(v) < 100 ? 2 : Math.abs(v) < 10_000 ? 1 : 0) : col!.digits);
  if (op.do === 'aggregate') {
    const v = calculate(op.how, counted.map((i) => t.values[i]![op.column]!));
    const edge = op.how === 'min' || op.how === 'max' ? counted.filter((i) => t.values[i]![op.column] === v) : null;
    return {
      answer: {
        title: `${a[op.how]}, ${col!.label}: ${say(col!, v, lang, digits(v, op.how))}`,
        text: text(edge && a.at(edge.slice(0, 5).map((i) => nameOf(t, i)).join(', ')), a.over(n(counted.length)), which, missing > 0 && a.without(n(missing)), extra(edge ?? rows)),
        rows: edge ? lines(edge, [op.column]) : undefined,
        note,
      },
      rows: edge ?? (said ? rows : null),
      value: op.column,
    };
  }
  const groups = new Map<string, number[]>();
  for (const i of rows) {
    const key = String(t.cells[i]![op.by] ?? '') || a.blank;
    groups.set(key, [...(groups.get(key) ?? []), i]);
  }
  const list = [...groups]
    .map(([name, rs]) => {
      const vs = op.column === null ? [] : rs.map((i) => t.values[i]![op.column!]!).filter((v) => v !== null);
      return { name, rs, v: op.column === null ? rs.length : vs.length ? calculate(op.how, vs) : null };
    })
    .sort((x, y) => (op.n && op.low ? (x.v ?? Infinity) - (y.v ?? Infinity) : (y.v ?? -Infinity) - (x.v ?? -Infinity)))
    .slice(0, op.n ?? groups.size);
  const show = (v: number | null) => (col ? (v === null ? d.noNumber : say(col, v, lang, digits(v, op.how))) : d.rows(v ?? 0));
  const kept = op.n ? rows.filter((i) => list.some((g) => g.rs.includes(i))) : rows;
  return {
    answer: {
      title: op.n ? (op.low ? a.bottom : a.top)(n(list.length), `${t.columns[op.by]!.label}, ${col?.label ?? ''}`) : a.groups(t.columns[op.by]!.label) + (col ? ` · ${a[op.how]}, ${col.label}` : ''),
      text: text(a.groupsText(n(groups.size)), list.slice(0, 5).map((g) => `${g.name}: ${show(g.v)}`).join('; ') + (list.length > 5 ? '…' : '.'), which, missing > 0 && a.without(n(missing)), extra(kept)),
      rows: list.slice(0, MOST_ROWS).map((g) => {
        const at = g.rs.find((i) => spots[i]);
        return { name: g.name, value: show(g.v), place: at === undefined ? undefined : { ...place(at)!, name: g.name, class: 'city' } };
      }),
      note,
    },
    rows: said || op.n ? kept : null,
    value: op.by,
  };
}

const subOf = (t: Table, row: number) =>
  (['city', 'address'] as const).map((r) => t.cells[row]![roleOf(t, r)]).filter((v) => v && v !== nameOf(t, row)).join(', ');
/** The numbers of a row, said where the camera arrives. */
function factsOfRow(t: Table, row: number, main: number) {
  return [main, ...measures(t).filter((c) => c !== main)].slice(0, 4).flatMap((c) => {
    const v = t.values[row]![c]!;
    const col = t.columns[c]!;
    return v === null || col.plain ? [] : [{ id: `own-${c}`, label: col.label, value: v, digits: col.digits, unit: col.unit }];
  });
}

/** What is asked back when a column or a value is not clear. */
export function troubleOf(read: Exclude<Read, null | { query: Query }>, table: Table, file: string, text: string, lang: Language): Answer {
  const { a } = ownDict[lang];
  const titles = (list: readonly number[]) => list.map((c) => `«${table.columns[c]!.title}»`).join(', ');
  const tell = (title: string, text: string): Answer => ({ title, text, note: a.file(file), own: true });
  if ('choice' in read) {
    const { word, key, columns } = read.choice;
    own.set({ choice: { text, word: key, columns } });
    return tell(word ? a.which : a.needColumn, word ? a.whichText(word, titles(columns)) : a.needText(titles(columns)));
  }
  const numbers = titles(measures(table));
  return read.lacks === 'value' ? tell(a.noValue(read.word), a.noValueText) : tell(a.noColumn, numbers ? a.noColumnText(numbers) : a.noNumbers);
}

async function carry(d: Doing, read: Exclude<Read, null>) {
  const { table, spots, shown, name } = own.get();
  if (!table) return;
  const { a } = ownDict[d.lang];
  const tell = (title: string, text: string) => d.answer({ title, text, note: a.file(name), own: true });
  own.set({ choice: null, card: null });
  if (!('query' in read)) return d.answer(troubleOf(read, table, name, d.text, d.lang));
  const q = read.query;
  let centre: { at: LngLat; name: string } | null = null;
  if (q.near) {
    const { place } = q.near;
    const city = roleOf(table, 'city');
    const known = city < 0 ? [] : [...new Set(table.cells.map((r) => String(r[city] ?? '')))].filter((v) => v && sameName(place.toLowerCase(), v.toLowerCase()));
    const dataset = datasets.get().current?.id;
    const p = (dataset && (await townNamed(place, known, d.lang, dataset, d.signal))) || (await find(place, d.lang, null, d.signal));
    if (d.signal.aborted) return;
    if (!p) return tell(a.noWhere(q.near.place), a.noWhereText);
    centre = p;
  }
  const base = (q.among && shown) || table.cells.map((_, i) => i);
  const r = answerOf(q, table, spots, base, centre, d.lang, name);
  own.set({ shown: r.rows, ...(r.value !== undefined && { value: r.value }) });
  if (r.tour && r.tour.length > 1) await d.tour(r.tour.map((i): Place => ({ name: nameOf(table, i), at: spots[i]!.at, class: 'place', bounds: null, land: null, sub: subOf(table, i) || name, facts: factsOfRow(table, i, r.value!) })), null);
  if (d.signal.aborted) return;
  d.answer({ ...r.answer, own: true });
  frameRows((r.rows ?? base).flatMap((i) => (spots[i] ? [spots[i]!.at] : [])));
}

/** Questions about a table of the user that is on the map. Nothing of it goes to the model. */
export const readOwn: Reader = (text) => {
  const { table, picked } = own.get();
  if (!table) return null;
  const read = readQuery(text, table, picked);
  return read && ((d) => carry(d, read));
};
