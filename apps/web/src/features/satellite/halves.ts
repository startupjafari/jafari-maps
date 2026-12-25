import type { Language, LngLat } from '@jafari/maps';
import { nameOf } from '../../lib/catalog';
import type { Pair } from './days';
import { type Half, halfAt } from './half';
import { useDays } from './store';

/** What stands on both sides in the middle of the map. The name of the source is said when there are two. */
export function useHalves({ left, right }: Pair, at: LngLat, zoom: number, lang: Language): [Half, Half] {
  const days = useDays(right.layer, at);
  const others = useDays(left.layer.id === right.layer.id ? null : left.layer, at);
  const one = left.layer.id === right.layer.id;
  return ([[left, one ? days : others], [right, days]] as const).map(([h, load]) => {
    const x = halfAt(h, at, zoom, load, lang);
    return one ? x : { ...x, text: `${nameOf(h.layer.names, lang, h.layer.id)}, ${x.text}` };
  }) as [Half, Half];
}
