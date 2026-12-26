import type { Language } from '@jafari/maps';

/** Units as the descriptions of sources write them: kk, ru, en. One that is not here is shown as it is. */
const UNITS: Record<string, readonly [string, string, string]> = {
  m: ['м', 'м', 'm'],
  km: ['км', 'км', 'km'],
  km2: ['км²', 'км²', 'km²'],
  mi: ['миля', 'мили', 'mi'],
  mm: ['мм', 'мм', 'mm'],
  cm: ['см', 'см', 'cm'],
  'm/s': ['м/с', 'м/с', 'm/s'],
  'km/h': ['км/сағ', 'км/ч', 'km/h'],
  'm³/s': ['м³/с', 'м³/с', 'm³/s'],
  hPa: ['гПа', 'гПа', 'hPa'],
  MW: ['МВт', 'МВт', 'MW'],
  K: ['К', 'К', 'K'],
  people: ['адам', 'чел.', 'people'],
  per_1000: ['(1000 адамға)', 'на 1000 человек', 'per 1,000 people'],
  per_10000: ['(10 000 адамға)', 'на 10 000 человек', 'per 10,000 people'],
  per_km2: ['адам/км²', 'чел./км²', 'people/km²'],
  KZT: ['тг', 'тг', 'KZT'],
  mln_KZT: ['млн тг', 'млн тг', 'm KZT'],
  m2: ['м²', 'м²', 'm²'],
  m2_per_1000: ['м² (1000 адамға)', 'м² на 1000 человек', 'm² per 1,000 people'],
  per_1000_births: ['(1000 туғанға)', 'на 1000 родившихся', 'per 1,000 births'],
  births_per_woman: ['бала (бір әйелге)', 'детей на женщину', 'children per woman'],
  years: ['жас', 'лет', 'years'],
  USD: ['$', '$', '$'],
  bn_USD: ['млрд $', 'млрд $', '$ bn'],
  intl_USD: ['халықар. $', 'межд. $', 'intl $'],
  beds: ['төсек', 'коек', 'beds'],
  schools: ['мектеп', 'школ', 'schools'],
  ha: ['га', 'га', 'ha'],
  t: ['т', 'т', 't'],
  'µg/m³': ['мкг/м³', 'мкг/м³', 'µg/m³'],
};
const INDEX = { kk: 0, ru: 1, en: 2 } as const;
export const unitName = (u: string, l: Language) => UNITS[u]?.[INDEX[l]] ?? u;
