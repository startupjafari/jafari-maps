import { readSelfAsk } from './self-read';
import type { Reader } from './turns';

/** "Remember this place as home", "switch the layer on", "undo". */
export const readSelf: Reader = (text) => {
  const ask = readSelfAsk(text);
  return ask && (async (d) => (await import('./self')).carrySelf(ask, d));
};
