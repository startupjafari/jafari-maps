import type { LngLat } from '@jafari/maps';
import { isAbort } from '../../lib/api';
import { datasets } from '../../lib/data';
import { settings } from '../../lib/settings';
import { createStore, useStore } from '../../lib/store';
import { addressOf, AT_MOST, Busy, findAll, type Found, keyOf, makeFinder } from './own-find';
import type { Geometry } from '../../lib/geofiles';
import { type Book, type FileFault, FileProblem, isPhoto, LIMITS, type Raw, readFile } from './own-read';
import { measures, roleOf, type Table, understandTable } from './own-table';

/** Where a row is, and how well it is known. `file`: the place stands in the file. */
export interface Spot {
  at: LngLat;
  sure: 'file' | 'sure' | 'rough';
  as: string;
  /** A line or an area that the place is the middle of. */
  shape?: Geometry;
}
/** A file that was open before: two of them can be joined and compared. */
export interface Before {
  name: string;
  table: Table;
  spots: readonly (Spot | null)[];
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
  /** Its addresses wait for a yes: nothing is looked for without it. */
  asks: boolean;
  before: Before | null;
  /** What is to be known of how the file was read. */
  note: Raw['note'] | null;
  /** Pictures by their names, as long as the file is open. */
  photos: ReadonlyMap<string, string>;
}
const START: State = { name: '', book: null, sheet: 0, table: null, spots: [], asked: new Map(), waiting: 0, finding: null, reading: false, fault: null, value: null, shown: null, choice: null, picked: new Map(), card: null, asks: false, before: null, note: null, photos: new Map() };
/** Lives only in the memory of the tab, and only while Nano is open. */
export const own = createStore<State>(START);
export const useOwn = <R>(select: (s: State) => R) => useStore(own, select);

let work = new AbortController();
const renew = () => {
  work.abort();
  work = new AbortController();
  return work.signal;
};

const letGo = () => own.get().photos.forEach((url) => URL.revokeObjectURL(url));
export function dropOwn() {
  work.abort();
  letGo();
  own.set({ ...START });
}
const kept = (): Before | null => {
  const { name, table, spots, before } = own.get();
  return table ? { name, table, spots } : before;
};
/** Several files at once: photos, the parts of a shapefile, or two tables to be joined or compared. */
export async function takeFiles(files: readonly File[]) {
  if (files.length < 2) return files[0] && takeFile(files[0]);
  const heads = await Promise.all(files.map(async (f) => new Uint8Array(await f.slice(0, 16).arrayBuffer())));
  const photos = files.filter((_, i) => isPhoto(heads[i]!));
  if (photos.length === files.length || files.some((f) => /\.shp$/i.test(f.name))) {
    const all = photos.length === files.length;
    return take(all ? photos.map((f) => f.name).slice(0, 2).join(', ') + (photos.length > 2 ? '…' : '') : files.find((f) => /\.shp$/i.test(f.name))!.name, files);
  }
  // The first is the older one.
  for (const f of files.slice(0, 2)) await takeFile(f);
}
export const takeFile = (file: File) => take(file.name, [file]);
/** Photos together may be larger than a table; each of them is read alone. */
const PHOTOS = 200;
async function read(files: readonly File[], signal: AbortSignal): Promise<Book> {
  const [only] = files;
  if (files.length === 1 && only!.size > LIMITS.bytes) throw new FileProblem('big');
  const first = new Uint8Array(await only!.slice(0, 16).arrayBuffer());
  if (isPhoto(first)) {
    // What was written about the picture stands at its beginning, in a HEIC sometimes at its end.
    const list = await Promise.all(files.slice(0, PHOTOS).map(async (f) => ({ name: f.name, bytes: new Uint8Array(await (f.size > 8_000_000 ? new Blob([f.slice(0, 2_000_000), f.slice(-2_000_000)]) : f).arrayBuffer()) })));
    if (!signal.aborted) own.set({ photos: new Map(files.slice(0, PHOTOS).map((f) => [f.name, URL.createObjectURL(f)])) });
    return (await import('./own-photo')).readPhotos(list);
  }
  if (files.length === 1) return readFile(only!.name, new Uint8Array(await only!.arrayBuffer()));
  if (files.reduce((n, f) => n + f.size, 0) > 3 * LIMITS.bytes) throw new FileProblem('big');
  return (await import('./own-geo')).readParts(new Map(await Promise.all(files.map(async (f) => [f.name, new Uint8Array(await f.arrayBuffer())] as const))));
}
async function take(name: string, files: readonly File[]) {
  const signal = renew();
  const before = kept();
  letGo();
  own.set({ ...START, name, before, reading: true });
  try {
    const book = await read(files, signal);
    if (signal.aborted) return;
    own.set({ book });
    await openSheet(book.first, signal);
  } catch (e) {
    if (!signal.aborted) own.set({ ...START, name, before, fault: e instanceof FileProblem ? e.fault : 'broken' });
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
  // Some rows may have been left out, so the form is found by its middle and not by its number.
  const shapes = new Map(raw.shapes?.flatMap((g, i) => (g && raw.at?.[i] ? [[raw.at[i]!, g] as const] : [])));
  const spots = table.at.map((at): Spot | null => {
    const shape = at && shapes.get(at);
    return at && { at, sure: 'file', as: '', ...(shape && { shape }) };
  });
  own.set({ sheet, table, spots, asked: new Map(), waiting: 0, finding: null, reading: false, fault: null, value: measures(table).find((c) => !table.columns[c]!.plain) ?? null, shown: null, choice: null, picked: new Map(), card: null, note: raw.note ?? null });
  const waiting = missing().size;
  // The addresses leave the browser only when the user has said so.
  own.set({ waiting, asks: waiting > 0 });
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
  own.set({ fault: null, waiting: 0, asks: false });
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
  const waiting = missing().size;
  own.set({ waiting, asks: waiting > 0 });
}

/** Another table instead of the open one: joined, compared, or changed by a word. What was found stays; `null` in `spots` can be looked for. */
export function putTable(o: { name?: string; table: Table; spots: readonly (Spot | null)[]; value?: number | null }) {
  renew();
  const was = own.get();
  own.set({ ...(o.name !== undefined && { name: o.name, book: null, sheet: 0, note: null }), table: o.table, spots: o.spots, value: o.value !== undefined ? o.value : was.value, shown: null, choice: null, card: null, finding: null, fault: null, asks: false });
  own.set({ waiting: missing().size });
}
/** Everything about the table as it is now, to be put back. */
export function snapshotOwn(): () => void {
  const was = own.get();
  return () => {
    renew();
    own.set({ ...was, finding: null, choice: null, card: null });
  };
}
