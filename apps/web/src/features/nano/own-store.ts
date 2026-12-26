import type { LngLat } from '@jafari/maps';
import { isAbort } from '../../lib/api';
import { datasets } from '../../lib/data';
import { settings } from '../../lib/settings';
import { createStore, useStore } from '../../lib/store';
import { addressOf, AT_MOST, Busy, findAll, type Found, keyOf, makeFinder } from './own-find';
import { type Book, type FileFault, FileProblem, LIMITS, readFile } from './own-read';
import { measures, roleOf, type Table, understandTable } from './own-table';

/** Where a row is, and how well it is known. `file`: the place stands in the file. */
export interface Spot {
  at: LngLat;
  sure: 'file' | 'sure' | 'rough';
  as: string;
}
/** A question that fits several columns. */
export interface Choice {
  text: string;
  word: string;
  columns: readonly number[];
}
interface State {
  name: string;
  book: Book | null;
  sheet: number;
  table: Table | null;
  /** One for each row; `null`: not on the map. */
  spots: readonly (Spot | null)[];
  /** The addresses that were asked for, by their keys. */
  asked: ReadonlyMap<string, Found>;
  /** Different addresses that were not asked for yet. */
  waiting: number;
  finding: { done: number; all: number; wait: number } | null;
  reading: boolean;
  fault: FileFault | 'busy' | 'search' | null;
  /** The column that gives the points their colour and size. */
  value: number | null;
  /** Rows that an answer has left on the map; `null`: all. */
  shown: readonly number[] | null;
  choice: Choice | null;
  picked: ReadonlyMap<string, number>;
  /** The row of the open card. */
  card: number | null;
}
const START: State = { name: '', book: null, sheet: 0, table: null, spots: [], asked: new Map(), waiting: 0, finding: null, reading: false, fault: null, value: null, shown: null, choice: null, picked: new Map(), card: null };
/** Lives only in the memory of the tab, and only while Nano is open. */
export const own = createStore<State>(START);
export const useOwn = <R>(select: (s: State) => R) => useStore(own, select);

let work = new AbortController();
const renew = () => {
  work.abort();
  work = new AbortController();
  return work.signal;
};

export function dropOwn() {
  work.abort();
  own.set({ ...START });
}
export async function takeFile(file: File) {
  const signal = renew();
  own.set({ ...START, name: file.name, reading: true });
  try {
    if (file.size > LIMITS.bytes) throw new FileProblem('big');
    const book = await readFile(file.name, new Uint8Array(await file.arrayBuffer()));
    if (signal.aborted) return;
    own.set({ book });
    await openSheet(book.first, signal);
  } catch (e) {
    if (!signal.aborted) own.set({ ...START, name: file.name, fault: e instanceof FileProblem ? e.fault : 'broken' });
  }
}
export async function chooseSheet(sheet: number) {
  const signal = renew();
  own.set({ reading: true, fault: null });
  try {
    await openSheet(sheet, signal);
  } catch (e) {
    if (!signal.aborted) own.set({ reading: false, finding: null, sheet, table: null, spots: [], shown: null, waiting: 0, fault: e instanceof FileProblem ? e.fault : 'broken' });
  }
}
async function openSheet(sheet: number, signal: AbortSignal) {
  const raw = await own.get().book!.rows(sheet);
  if (signal.aborted) return;
  const table = understandTable(raw);
  if (!table.cells.length) throw new FileProblem('empty');
  const spots = table.at.map((at): Spot | null => at && { at, sure: 'file', as: '' });
  own.set({ sheet, table, spots, asked: new Map(), waiting: 0, finding: null, reading: false, fault: null, value: measures(table).find((c) => !table.columns[c]!.plain) ?? null, shown: null, choice: null, picked: new Map(), card: null });
  await findPlaces();
}

/** The rows without a place, by their address. */
function missing(): Map<string, number[]> {
  const { table, spots, asked } = own.get();
  const out = new Map<string, number[]>();
  if (!table || !(['address', 'city', 'region'] as const).some((r) => roleOf(table, r) >= 0)) return out;
  spots.forEach((s, i) => {
    if (s) return;
    const a = addressOf(table, i);
    if (!a.address && !a.city) return;
    const key = keyOf(a);
    if (!asked.has(key)) out.set(key, [...(out.get(key) ?? []), i]);
  });
  return out;
}

/** Looks for the next addresses. Only they leave the tab, and only for the server of the map. */
export async function findPlaces() {
  const signal = renew();
  const { table } = own.get();
  const dataset = datasets.get().current?.id;
  const rows = missing();
  if (!table || !rows.size) return own.set({ waiting: 0 });
  if (!dataset) return own.set({ waiting: rows.size, fault: 'search' });
  const list = [...rows].slice(0, AT_MOST).map(([key, [first]]) => ({ key, address: addressOf(table, first!) }));
  let done = 0;
  let wait = 0;
  const tell = () => own.set({ finding: { done, all: list.length, wait } });
  own.set({ fault: null, waiting: 0 });
  tell();
  const one = makeFinder(settings.get().language, dataset, signal, (s) => {
    if (signal.aborted || wait === s) return;
    wait = s;
    tell();
  });
  let fault: State['fault'] = null;
  try {
    await findAll(list, one, (key, f) => {
      if (signal.aborted) return;
      done++;
      const { spots, asked } = own.get();
      const next = [...spots];
      if (f.at && f.sure !== 'none') for (const i of rows.get(key)!) next[i] = { at: f.at, sure: f.sure, as: f.as };
      own.set({ spots: next, asked: new Map(asked).set(key, f) });
      tell();
    });
  } catch (e) {
    if (signal.aborted) return;
    if (!isAbort(e)) fault = e instanceof Busy ? 'busy' : 'search';
  }
  if (!signal.aborted) own.set({ finding: null, fault, waiting: missing().size });
}
export function stopFinding() {
  work.abort();
  own.set({ finding: null, waiting: missing().size });
}
/** The user has said which column holds the addresses. */
export function chooseAddress(column: number) {
  const { table } = own.get();
  if (!table) return;
  own.set({ table: { ...table, columns: table.columns.map((c, i) => (i === column ? { ...c, role: 'address' } : c.role === 'address' ? { ...c, role: null } : c)) }, asked: new Map() });
  void findPlaces();
}
