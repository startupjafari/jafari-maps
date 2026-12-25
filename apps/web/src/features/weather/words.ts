import type { Language } from '@jafari/maps';
import { date, dayTime } from '../../i18n/plural';
import { type WeatherDict, weatherDict } from '../../i18n/weather';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { fieldOf } from './store';

/** "Thu, 24 Dec, 17:00", in the time of the reader. */
export const when = (lang: Language, ms: number) => `${weatherDict[lang].days[new Date(ms).getDay()]}, ${dayTime(lang, ms)}`;
export const dayOf = (lang: Language, ms: number) => `${weatherDict[lang].days[new Date(ms).getDay()]}, ${date(lang, ms)}`;

const own = (w: Record<string, string>, k: string) => (Object.hasOwn(w, k) ? w[k] : undefined);
/** Short: that it is a forecast is said around it. A quantity we do not know has the name from the catalogue. */
export const quantity = (l: CatalogLayer, c: WeatherDict, lang: Language) => own(c.fields, fieldOf(l)) ?? nameOf(l.names, lang, l.id);
export const hintOf = (l: CatalogLayer, c: WeatherDict) => own(c.hints, fieldOf(l));

export const TIER = /^clouds-/;
