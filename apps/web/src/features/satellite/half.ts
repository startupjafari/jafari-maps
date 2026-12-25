import type { Language, LngLat } from '@jafari/maps';
import { pictureDate, satelliteDict } from '../../i18n/satellite';
import { type OfHalf, seenAt, seenFrom } from './days';

export interface Half {
  /** The real day of the picture in the middle of the map, or why there is none. */
  text: string;
  /** Its date, UTC; `null` when it is not known or there is no picture. */
  at: number | null;
}

export function halfAt({ layer, day }: OfHalf, at: LngLat, zoom: number, load: Parameters<typeof seenAt>[3], lang: Language): Half {
  const c = satelliteDict[lang].compare;
  const r = layer.raster!;
  const seen = zoom < seenFrom(r) ? null : seenAt(layer, day, at, load);
  const date = seen?.is === 'day' ? seen.day.at : seen?.is === 'whole' ? seen.at : null;
  if (date !== null) return { text: pictureDate(lang, date, r.dated), at: date };
  return { text: seen?.is === 'loading' ? c.looking : seen?.is === 'failed' ? c.unknown : c.empty, at: null };
}
