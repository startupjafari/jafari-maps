import { own } from './own-store';
import { readDayText } from './day-words';
import type { Reader } from './turns';

/** "Visit these 8 points in a day": the order, the hours and the way. */
export const readDay: Reader = (text) => {
  const ask = readDayText(text, !!own.get().table);
  return ask && ((d) => import('./day-run').then((m) => m.carry(d, ask)));
};
