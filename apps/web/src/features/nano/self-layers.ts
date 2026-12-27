import type { Language } from '@jafari/maps';
import { type CatalogLayer, isPicture, nameOf } from '../../lib/catalog';
import type { Sky } from '../../lib/nav';
import { bases, fold } from './names';
import type { Topic } from './plan';
import { topicOf } from './topics';

/*
 * A layer by the words of the user. The list is the catalogue of the server, in all three languages: a source that is added there can be
 * switched on in words the same day.
 */

export interface Found {
  layer: CatalogLayer;
  /** One of its subcategories: "schools" of education. */
  kind: string | null;
  name: string;
  score: number;
}
/** Say nothing of which layer it is. */
const EMPTY = new Set('и в на по из с для слой слои мой мои наш весь все всё данные карта карту карте the a of in on and layer layers map data all жане мен бен пен кабат кабаттар карта картада'.split(' '));
const wordsIn = (s: string) => fold(s.replace(/\(.*?\)/g, ' ')).split(/[^\p{L}\p{N}]+/u).filter((w) => w.length > 1 && !EMPTY.has(w));
const ENDING = /^(?:|[аяыиуюеёоэй]|ов|ев|ей|ой|ый|ий|ая|яя|ое|ые|ие|ых|их|ам|ям|ах|ях|ию|ия|ий|ами|ями|ого|ому|(?:лар|лер|дар|дер|тар|тер)\p{L}*|(?:ны|ні|ды|ді|ты|ті)|e?s|y|ies)$/u;
function same(said: string, name: string): boolean {
  if (said === name || bases(said).includes(name) || bases(name).includes(said)) return true;
  let i = 0;
  while (i < said.length && said[i] === name[i]) i++;
  // Another ending: "аэропортов" and "аэропорты", but not "порты" and "портал".
  return i >= 3 && ENDING.test(said.slice(i)) && ENDING.test(name.slice(i));
}
const bestOf = (said: readonly string[], names: Partial<Record<string, string>>) =>
  Math.max(0, ...Object.values(names).map((n) => {
    const own = wordsIn(n ?? '');
    return own.length && said.every((w) => own.some((o) => same(w, o))) ? said.length / Math.max(said.length, own.length) : 0;
  }));

/** The best first. `first`: the layers that a topic of a show stands for. */
export function layersNamed(what: string, all: readonly CatalogLayer[], lang: Language, first: (t: Topic) => readonly CatalogLayer[]): Found[] {
  const said = wordsIn(what);
  if (!said.length) return [];
  const topic = topicOf(what);
  const meant = topic ? first(topic) : [];
  const out: Found[] = [];
  for (const layer of all) {
    if (isPicture(layer)) continue;
    const own = bestOf(said, layer.names) + (meant[0] === layer ? 1 : 0);
    // Of other sources they are marks, not things: a river of the cameras is no river.
    const kinds = (layer.origin === 'map' ? layer.categories : []).map((c) => ({ c, score: bestOf(said, c.names) - 0.02 })).sort((a, b) => b.score - a.score);
    const kind = kinds[0] && kinds[0].score > own ? kinds[0] : null;
    // A subcategory that is the whole layer is the layer.
    if (kind) out.push({ layer, kind: layer.categories.length > 1 ? kind.c.id : null, name: nameOf(kind.c.names, lang, kind.c.id), score: kind.score });
    else if (own > 0) out.push({ layer, kind: null, name: nameOf(layer.names, lang, layer.id), score: own });
  }
  return out.filter((f) => f.score >= 0.25).sort((a, b) => b.score - a.score);
}
/** Several that fit equally well: it is better to ask. */
export const equals = (list: readonly Found[]): Found[] => (list[0] ? list.filter((x) => x.score > list[0]!.score - 0.04).slice(0, 6) : []);

const FLYING: readonly [keyof Sky, RegExp][] = [
  ['aircraft', /самол|борт(?:ы|ов)|ұшақ|aircraft|(?:^|\s)planes?(?:\s|$)|airplane|flights/i],
  ['satellites', /спутник(?!ов\S+ (?:сним|карт))|жерсерік|satellites?(?! (?:image|picture))|(?:^|\s)мкс(?:\s|$)/i],
  ['ships', /корабл|(?:^|\s)суд(?:а|ов)(?:\s|$)|кеме|ships?(?:\s|$)|vessel/i],
];
/** What moves by itself has no layer in the catalogue. */
export const flyingIn = (what: string): keyof Sky | null => FLYING.find(([, r]) => r.test(what))?.[0] ?? null;
export const EVERYTHING = /^(?:all|все|всё|всех|барлық|барлығын|бәрін|everything)$/i;
export const EVENTS = /^(?:(?:центр\s+)?событи[йяе]|ситуационн\S+ центр|events|situation cent(?:er|re)|оқиғалар\S*|оқиғалар орталығ\S*)$/i;
