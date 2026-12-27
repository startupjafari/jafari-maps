import { readRiskText } from './risk-read';
import type { Reader } from './turns';

/** "What has happened near", "who is within the fire", "a drill". */
export const readRisk: Reader = (text) => {
  const ask = readRiskText(text);
  return ask && ((d) => (ask.is === 'weather-all' ? import('./sky-run').then((m) => m.tell(d, () => m.atAll(d, ask.day))) : import('./risk-run').then((m) => m.carry(d, ask))));
};
