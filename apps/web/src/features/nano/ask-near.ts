import { readNearText } from './near-words';
import type { Reader } from './turns';

/** What is around: "the nearest pharmacy", "what is open now", "fuel on the way", "how many schools are in this district". */
export const readNear: Reader = (text) => {
  const ask = readNearText(text);
  return ask && ((d) => import('./near-run').then((m) => m.carry(d, ask)));
};
