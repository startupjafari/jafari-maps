import { readSelfAsk } from './self-read';
import type { Reader } from './turns';

/** "The satellite style of the map" is said in any order; self-read.ts knows one of them. A word for satellites alone is what flies. */
const SPUTNIK = /^(?:(?:включи|сделай|поставь|покажи|переключи(?:сь)?(?: на)?|show(?: me)?|use|set|switch to|turn on)\s+)?(?:the\s+)?(?:спутников(?:ый|ая|ую|ое)\s+(?:стиль|вид|карт[аеуы]|режим|слой|подложк[ауи])(?:\s+карт[аеуы])?|(?:стиль|вид|режим|карт[ауы])\s+(?:карт[ауы]\s+)?(?:со\s+спутника|спутников(?:ый|ая)|спутник|из\s+космоса)|(?:жерсерік\p{L}*|спутник\p{L}*)\s+(?:карта\p{L}*\s+)?(?:стил|көрініс|режим|карта)\p{L}*|satellite\s+(?:map|style|view|mode|layer|imagery)(?:\s+(?:style|view|mode))?|map\s+from\s+(?:a\s+)?satellite)(?:\s+(?:қос|көрсет|қой|аш|please))?[.!?]*$/iu;

/** Requests to Jafari Nano about itself: "remember this place as home", "switch the layer on", "undo", "why this answer". */
export const readSelf: Reader = (text) => {
  // Pressed in the list of layers that fit equally well.
  if (/^[+−] \S/.test(text)) return async (d) => (await import('./self')).switchPicked(d);
  const ask = readSelfAsk(SPUTNIK.test(text.trim()) ? 'спутниковая карта' : text);
  return ask && (async (d) => (await import('./self')).carrySelf(ask, d));
};
