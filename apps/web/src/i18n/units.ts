import type { Language } from '@jafari/maps';

/** Units as the descriptions of sources write them: kk, ru, en. One that is not here is shown as it is. */
const UNITS: Record<string, readonly [string, string, string]> = {
  m: ['м', 'м', 'm'],
  km: ['км', 'км', 'km'],
  mi: ['миля', 'мили', 'mi'],
  mm: ['мм', 'мм', 'mm'],
  cm: ['см', 'см', 'cm'],
  'm/s': ['м/с', 'м/с', 'm/s'],
  'km/h': ['км/сағ', 'км/ч', 'km/h'],
  'm³/s': ['м³/с', 'м³/с', 'm³/s'],
  hPa: ['гПа', 'гПа', 'hPa'],
  MW: ['МВт', 'МВт', 'MW'],
  K: ['К', 'К', 'K'],
  'µg/m³': ['мкг/м³', 'мкг/м³', 'µg/m³'],
};
const INDEX = { kk: 0, ru: 1, en: 2 } as const;
export const unitName = (u: string, l: Language) => UNITS[u]?.[INDEX[l]] ?? u;
