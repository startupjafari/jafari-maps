import type { Dict } from '../i18n/ru';
import type { CatalogLayer, Names, ThingCard } from './catalog';
import { nameOf } from './catalog';
import type { Language } from '@jafari/maps';

/** The word that catalogues of earthquakes share: crates/dataengine/sources. */
const QUAKES = 'earthquakes';
type Words = Pick<Dict, 'catalog'>;

const magnitude = (card: ThingCard): number | null => {
  const v = card.props.find((p) => p.id === 'magnitude')?.value;
  return typeof v === 'number' ? v : null;
};

export const isQuake = (l: Pick<CatalogLayer, 'sameEvent'> | null | undefined) => l?.sameEvent === QUAKES;

/**
 * The heading of a card in the language of the reader. A catalogue names an earthquake after a region and in English only:
 * the magnitude is what one looks for first, the words of the source keep a line of their own.
 */
export function thingTitle(card: ThingCard, layer: CatalogLayer | undefined, lang: Language, t: Words, number: (v: number) => string): { title: string; original: string } {
  const original = nameOf(card.names, lang, '');
  const m = magnitude(card);
  // The catalogue of layers may come after the card.
  if (!(isQuake(layer) || (!layer && m !== null))) return { title: original, original: '' };
  return { title: m === null ? t.catalog.quake.plain : t.catalog.quake.of(number(m).replace(/^-/, '\u2212')), original };
}

/** A mark of the map knows its class of magnitude, not the number. */
export function markTitle(m: { name: string; category: string | null }, layer: Pick<CatalogLayer, 'sameEvent' | 'categories'>, lang: Language, t: Words): { title: string; original: string } {
  if (!isQuake(layer)) return { title: m.name, original: '' };
  const kind: Names = layer.categories.find((c) => c.id === m.category)?.names ?? {};
  const range = nameOf(kind, lang, '');
  return { title: range ? t.catalog.quake.range(range[0]!.toLocaleLowerCase(lang) + range.slice(1)) : t.catalog.quake.plain, original: m.name };
}
