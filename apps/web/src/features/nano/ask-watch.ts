import { wantsBrief } from './brief-read';
import { hasSaved } from './mine-objects';
import { own } from './own-store';
import type { Reader } from './turns';
import { readWatching } from './watch-read';

/** Tell me when something happens near my places, and what is being watched. */
export const readWatch: Reader = (text) => {
  if (wantsBrief(text)) return async (d) => (await import('./brief')).carryBrief(d);
  const ask = readWatching(text, { table: own.get().table, places: hasSaved() });
  return ask && (async (d) => (await import('./watch')).carryWatch(ask, d));
};
