import { places } from '../places/store';
import { own } from './own-store';
import { nameOf } from './own-table';
import { meant, readSheetAsk } from './sheet-words';
import type { Reader } from './turns';

/** Files of the user: checked, joined, compared and changed by a word; documents that belong to a place. */
export const readSheet: Reader = (text) => {
  const { table, before } = own.get();
  const known = (word: string) => !!table?.cells.some((_, i) => meant(word, nameOf(table, i)) === 2) || !!places.get().items?.some((p) => meant(word, p.name) === 2);
  const ask = readSheetAsk(text, { table, before: before !== null, names: known });
  return ask && (async (d) => (await import('./sheet-run')).carrySheet(ask, d));
};
