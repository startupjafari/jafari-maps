import { readDeckAsk } from './deck-words';
import { own } from './own-store';
import type { Reader } from './turns';

/** Slides, reports about many places, charts, a guide through a town, a screen for a hall, a map for another site. */
export const readDeck: Reader = (text, _lang, last) => {
  const ask = readDeckAsk(text, { file: own.get().table !== null, last: last?.places.at(-1)?.name ?? null });
  return ask && (async (d) => (await import('./deck-run')).carryDeck(ask, d));
};
