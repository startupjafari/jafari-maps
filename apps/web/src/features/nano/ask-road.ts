import { readRoadText } from './road-words';
import { road } from './road-store';
import type { Reader } from './turns';

/** "On foot to the park", "where can I be in 30 minutes", "stop in Talgar". */
export const readRoad: Reader = (text, _lang, last) => {
  const shown = !!last && ((last.answer !== null && last.answer === road.get().answer) || (last.plan.do === 'route' && last.places.length > 1));
  const ask = readRoadText(text, shown);
  return ask && ((d) => import('./road-run').then((m) => m.carry(d, ask)));
};
