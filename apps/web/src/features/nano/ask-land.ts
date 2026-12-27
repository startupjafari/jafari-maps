import { readLandText } from './land-read';
import type { Reader } from './turns';

/** "Measure the area", "what is seen from here", "slopes under 5 degrees". */
export const readLand: Reader = (text) => {
  const ask = readLandText(text);
  return ask && ((d) => import('./land-run').then((m) => m.carry(d, ask)));
};
