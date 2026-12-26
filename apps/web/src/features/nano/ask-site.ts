import { readSiteText } from './site-words';
import type { Reader } from './turns';

/** "Where to open a pharmacy in Almaty?": places of a town by their marks. */
export const readSite: Reader = (text) => {
  const ask = readSiteText(text);
  return ask && ((d) => import('./site-run').then((m) => m.carry(d, ask)));
};
