import type { LngLat } from '@jafari/maps';
import { useLang } from '../i18n';
import { bodiesDict } from '../i18n/bodies';
import { num } from '../i18n/plural';

/** "20,19° с. ш., 30,77° в. д.": on a body letters tell more than signs. */
export function usePlace() {
  const lang = useLang();
  const { sides } = bodiesDict[lang];
  return ([lon, lat]: LngLat, digits = 3) => `${num(lang, Math.abs(lat), digits, Math.min(digits, 2))}°\u00A0${lat < 0 ? sides.s : sides.n}, ${num(lang, Math.abs(lon), digits, Math.min(digits, 2))}°\u00A0${lon < 0 ? sides.w : sides.e}`;
}
