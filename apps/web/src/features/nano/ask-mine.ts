import { hasSaved } from './mine-objects';
import { readAsk } from './mine-read';
import { own } from './own-store';
import type { Reader } from './turns';

/** Places of the user together with what happens in the world: "which branches are in the zone of the hurricane?" */
export const readMine: Reader = (text) => {
  const ask = readAsk(text, { table: own.get().table, places: hasSaved() });
  return ask && (async (d) => (await import('./mine')).carryMine(ask, d));
};
