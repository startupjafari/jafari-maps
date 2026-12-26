import { readSelfAsk } from './self-read';
import type { Reader } from './turns';

/** Requests to Jafari Nano about itself: "remember this place as home", "switch the layer on", "undo", "why this answer". */
export const readSelf: Reader = (text) => {
  // Pressed in the list of layers that fit equally well.
  if (/^[+−] \S/.test(text)) return async (d) => (await import('./self')).switchPicked(d);
  const ask = readSelfAsk(text);
  return ask && (async (d) => (await import('./self')).carrySelf(ask, d));
};
