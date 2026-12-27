import { readDayText } from './day-words';
import { readCars, readFleetText } from './fleet-words';
import { lastRound } from './day-last';
import { own } from './own-store';
import type { Reader } from './turns';

/** "Where are my cars now", "which one is nearer to the client": own devices only, never people. */
export const readFleet: Reader = (text) => {
  const cars = readCars(text);
  const day = cars && readDayText(cars.rest, !!own.get().table);
  if (cars && day) return (d) => import('./fleet-round').then((m) => m.share(d, day, cars));
  const ask = readFleetText(text, lastRound.get().courses.length > 0);
  return ask && ((d) => import('./fleet-run').then((m) => m.carry(d, ask)));
};
