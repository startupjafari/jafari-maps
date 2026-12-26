import type { LngLat } from '@jafari/maps';
import { nearestSettlement, search } from '../../lib/api';
import { datasets } from '../../lib/data';
import { haversine } from '../../lib/geo';
import { nav } from '../../lib/nav';
import { loadPlaces, places as saved } from '../places/store';
import type { DayAsk } from './day-words';
import { find } from './facts';
import { answerOf } from './own';
import { readQuery } from './own-ask';
import { fold, makeFinder } from './own-find';
import { own } from './own-store';
import { nameOf } from './own-table';
import { forms } from './plan';
import type { Doing } from './turns';

export interface Point {
  name: string;
  at: LngLat;
  /** Only its street or town was found. */
  rough?: boolean;
}
export interface Points {
  list: Point[];
  lost: string[];
  start: Point | null;
}
/** Why there is nothing to visit. */
export type Lack = 'need' | 'none' | 'notRead' | 'saved';

/** A name in the words has its case; the name on the map has none. */
const same = (a: string, b: string) => forms(a).some((x) => forms(b).some((y) => fold(x) === fold(y)));
/** Farther than this from all the others it is a namesake, m. */
const APART = 400_000;

/** "Абая 10": looked for in the town of the words, or in the one that is on the map. */
async function addressOf(name: string, town: string, d: Doing, dataset: string): Promise<Point | null> {
  const f = await makeFinder(d.lang, dataset, d.signal)({ address: name, city: town, country: '' });
  return f.at && { name, at: f.at, rough: f.sure !== 'sure' };
}

async function named(names: readonly string[], town: string | null, d: Doing): Promise<(Point | null)[]> {
  const dataset = datasets.get().current?.id;
  if (!dataset) return names.map(() => null);
  let city = town && forms(town)[0]!;
  if (town) city = (await find(town, d.lang, null, d.signal))?.name ?? city;
  else if (names.some((n) => /\d/.test(n)) && d.map.camera().zoom > 7) city = (await nearestSettlement(d.map.camera().center, d.lang, dataset, d.signal).catch(() => null))?.name ?? null;
  const mine = saved.get().items ?? [];
  const found = await Promise.all(
    names.map(async (n): Promise<Point | null> => {
      const own = mine.find((p) => same(p.name, n));
      if (own) return { name: own.name, at: own.position };
      if (/\d/.test(n) || town) {
        const a = await addressOf(n, city ?? '', d, dataset);
        if (a || town) return a;
      }
      const p = await find(n, d.lang, null, d.signal);
      return p && { name: p.name, at: p.at };
    }),
  );
  // One that is alone on another side of the world has a namesake near the others.
  const known = found.filter((p) => p !== null);
  return Promise.all(
    found.map(async (p, i) => {
      const others = known.filter((x) => x !== p);
      if (!p || others.length < 2 || others.some((x) => haversine(x.at, p.at) < APART) || others.some((x) => haversine(x.at, others[0]!.at) > APART)) return p;
      const hits = (await Promise.all(forms(names[i]!).slice(0, 3).map((q) => search({ q, lang: d.lang, limit: 6, near: others[0]!.at, dataset }, d.signal).catch(() => [])))).flat();
      const close = hits.find((h) => h.score >= 0.78 && haversine(h.position, others[0]!.at) < APART && same(h.name, names[i]!));
      return close ? { name: close.name, at: close.position } : p;
    }),
  );
}

/** Rows of the open table: those of the words, those that are on the map now, or all. */
async function ofTable(ask: DayAsk, d: Doing): Promise<Lack | { list: Point[]; lost: string[] }> {
  const { table, spots, shown, picked, name } = own.get();
  if (!table) return 'need';
  const all = table.cells.map((_, i) => i);
  let rows: readonly number[] = shown && !/(?<!\p{L})(?:все[хм]?|всю|барлы[қғ]\p{L}*|all|every)(?!\p{L})/iu.test(d.text) ? shown : all;
  if (ask.filter) {
    const read = readQuery(ask.filter, table, picked);
    if (!read || !('query' in read)) return 'notRead';
    const q = read.query;
    if (!q.conditions.length && !q.values.length && !q.near && q.operation.do !== 'top') return 'notRead';
    const near = q.near && (await find(q.near.place, d.lang, null, d.signal));
    if (q.near && !near) return 'notRead';
    rows = answerOf(q, table, spots, all, near, d.lang, name).rows ?? [];
    if (!rows.length) return 'none';
    own.set({ shown: rows });
  }
  const list = rows.flatMap((i): Point[] => (spots[i] ? [{ name: nameOf(table, i), at: spots[i]!.at, rough: spots[i]!.sure === 'rough' }] : []));
  return { list, lost: rows.filter((i) => !spots[i]).map((i) => nameOf(table, i)) };
}

export async function pointsOf(ask: DayAsk, d: Doing): Promise<Lack | Points> {
  let got: { list: Point[]; lost: string[] };
  let start: Point | null = null;
  if (!saved.get().items) await loadPlaces().catch(() => {});
  if (ask.from === 'names') {
    const found = await named(ask.names, ask.town, d);
    got = { list: found.filter((p) => p !== null), lost: ask.names.filter((_, i) => !found[i]) };
    const i = ask.start ? ask.names.findIndex((n) => same(n, ask.start!)) : -1;
    start = i < 0 ? null : (found[i] ?? null);
  } else if (ask.from === 'table') {
    const r = await ofTable(ask, d);
    if (typeof r === 'string') return r;
    got = r;
  } else if (ask.from === 'saved') {
    const items = saved.get().items ?? [];
    if (items.length < 2) return 'saved';
    got = { list: items.map((p) => ({ name: p.name, at: p.position })), lost: [] };
  } else {
    const told = d.last?.answer?.rows?.flatMap((r) => (r.place ? [{ name: r.place.name, at: r.place.at }] : [])) ?? [];
    got = { list: told.length > 1 ? told : (d.last?.places ?? []).map((p) => ({ name: p.name, at: p.at })), lost: [] };
    if (got.list.length < 2) return 'need';
  }
  if (ask.start && !start) {
    const here = /^(?:отсюда|меня|осы жер|мен|here|me|my location)$/i.test(ask.start) ? nav.get().here : null;
    const near = got.list[0]?.at;
    start = here ? { name: ask.start, at: here } : (got.list.find((p) => same(p.name, ask.start!)) ?? (await named([ask.start], ask.town, d))[0] ?? null);
    if (!start) got.lost.push(ask.start);
    // The same place under another name, and not a second stop beside it.
    else if (near) start = got.list.find((p) => haversine(p.at, start!.at) < 60) ?? start;
  }
  return { ...got, start };
}
