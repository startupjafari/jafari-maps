import type { Language } from '@jafari/maps';
import { t } from '../../i18n';
import { mineDict } from '../../i18n/nano-mine';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { unitName } from '../../i18n/units';
import type { Happening } from '../command/model';
import { eventName, magnitude } from './facts';
import type { Hazard } from './mine-events';

export const farOf = (lang: Language, km: number) => makeFormat(lang, t().units).distance(km * 1000);
/** What it was, in a few words: `M 5,2`, `PM2.5 180 мкг/м³`, the name of a storm or a volcano. */
export function eventWords(h: Hazard, e: Happening, lang: Language): string {
  if (h === 'quakes') return magnitude(e, lang) || mineDict[lang].one.quakes;
  if (h === 'air') return e.value === null ? mineDict[lang].one.air : `PM2.5 ${num(lang, e.value)}\u00A0${unitName('µg/m³', lang)}`;
  if (h === 'fires') return mineDict[lang].one.fires;
  return eventName(e, lang) || mineDict[lang].one[h];
}
