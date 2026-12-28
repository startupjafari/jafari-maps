import { readSkyText } from './sky-read';
import type { Reader } from './turns';

/** "When will the rain end", "sunset", "when does the ISS fly over". */
export const readSky: Reader = (text) => {
  const ask = readSkyText(text);
  return ask && ((d) => import('./sky-run').then((m) => m.carry(d, ask)));
};
