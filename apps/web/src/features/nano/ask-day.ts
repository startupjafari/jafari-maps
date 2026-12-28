import { own } from './own-store';
import { readDayText } from './day-words';
import type { Reader } from './turns';

/** "Visit these 8 points in a day": the order, the hours and the way. */
export const readDay: Reader = (text) => {
  // "Let us go round the towns" is a journey over them, unless an order or a day is spoken of.
  if (/қалалар\S* аралап/i.test(text) && !/рет|күн|тиімді/i.test(text)) return null;
  const ask = readDayText(text, !!own.get().table);
  return ask && ((d) => import('./day-run').then((m) => m.carry(d, ask)));
};
