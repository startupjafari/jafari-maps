import type { Language } from '@jafari/maps';
import { toCsv } from './own-table';

export type Cell = string | number | null;
/** Gives a table to the user as a file. */
export function saveCsv(head: readonly string[], body: readonly (readonly Cell[])[], name: string, lang: Language) {
  saveBlob(new Blob([toCsv(head, body, lang === 'en' ? ',' : ';')], { type: 'text/csv;charset=utf-8' }), `${name}.csv`);
}
export function saveBlob(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
