import type { LngLat } from '@jafari/maps';
import { newId } from '../../lib/id';
import { fold } from './own-find';
import { sameName, STOP, tokens } from './own-ask';
import { LIMITS } from './own-read';

/* Documents that belong to a place. The file and its words are kept in this browser and never sent anywhere. */

export interface Doc {
  id: string;
  name: string;
  place: string;
  at: LngLat;
  added: number;
  file: Blob;
  lines: string[];
}
let opened: Promise<IDBDatabase> | null = null;
function open(): Promise<IDBDatabase> {
  opened ??= new Promise((resolve, reject) => {
    const req = indexedDB.open('jafari-maps-docs', 1);
    req.onupgradeneeded = () => req.result.createObjectStore('docs', { keyPath: 'id' });
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => {
      opened = null;
      reject(req.error ?? new Error('IndexedDB'));
    };
  });
  return opened;
}
async function run<T>(mode: IDBTransactionMode, act: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const tx = db.transaction('docs', mode);
    const req = act(tx.objectStore('docs'));
    tx.oncomplete = () => resolve(req.result);
    tx.onabort = tx.onerror = () => reject(tx.error ?? new Error('IndexedDB'));
  });
}
export const allDocs = async () => ((await run('readonly', (s) => s.getAll())) as Doc[]).sort((a, b) => b.added - a.added);
export const putDoc = (d: Doc) => run('readwrite', (s) => s.put(d));
export const dropDoc = (id: string) => run('readwrite', (s) => s.delete(id));

/** Throws a `FileProblem` when there are no words to be read. */
export async function keepDoc(file: File, place: string, at: LngLat): Promise<Doc> {
  if (file.size > LIMITS.bytes) throw new RangeError();
  const { wordsOf } = await import('./own-doc');
  const doc: Doc = { id: newId(), name: file.name, place, at, added: Date.now(), file, lines: await wordsOf(file.name, new Uint8Array(await file.arrayBuffer())) };
  await putDoc(doc);
  return doc;
}

export interface Quote {
  doc: Doc;
  /** Which paragraph, from 1. */
  part: number;
  text: string;
}
const LONG = 260;
/** Paragraphs that have all the words in any form; those where they stand side by side first. */
export function searchDocs(docs: readonly Doc[], words: string, most = 50): Quote[] {
  const all = tokens(words).map((t) => t.w);
  const real = all.filter((w) => !STOP.has(w));
  const asked = real.length ? real : all;
  if (!asked.length) return [];
  const phrase = fold(words).replace(/\s+/g, ' ').trim();
  const out: (Quote & { score: number })[] = [];
  for (const doc of docs)
    doc.lines.forEach((line, i) => {
      const there = tokens(line).map((t) => t.w);
      if (!asked.every((w) => there.some((x) => x === w || (!/\d/.test(w) && sameName(w, x))))) return;
      const first = tokens(line).find((t) => asked.some((w) => t.w === w || sameName(w, t.w)));
      const at = Math.max(0, line.indexOf(first?.raw ?? '') - LONG / 3);
      const text = line.length <= LONG ? line : `${at ? '…' : ''}${line.slice(at, at + LONG).trim()}…`;
      out.push({ doc, part: i + 1, text, score: (fold(line).includes(phrase) ? 2 : 0) + 1 / (1 + there.length) });
    });
  return out.sort((a, b) => b.score - a.score).slice(0, most).map(({ score: _, ...q }) => q);
}
