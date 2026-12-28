import type { Language } from '@jafari/maps';
import { type AnalyticsDict, analyticsDict } from '../../i18n/analytics';
import { num } from '../../i18n/plural';
import { digitsOf } from './model';

const own = (o: Record<string, string>, k: string) => (Object.hasOwn(o, k) ? o[k]! : k);
/** A bound of a class: 0.05, 2, 1 500. */
export const bound = (lang: Language, v: number, digits = 3) => num(lang, v, digitsOf(v, digits));
/** What is measured, as a heading. A unit of a newer server is shown as it is. */
export const unitOf = (c: AnalyticsDict, unit: string) => own(c.units, unit);

/** A number of the server in words, all the digits it gave. People are parts of a larger cell, but of ten and more a part of a person says nothing. */
export function valued(lang: Language, unit: string, v: number): string {
  const c = analyticsDict[lang];
  if (unit === 'count') return c.objects(v);
  const s = num(lang, v, unit === 'people' && v >= 10 ? 0 : digitsOf(v, 5));
  return unit === 'people' ? c.people(v, s) : `${s}\u00A0${own(c.words, unit)}`;
}
/** Classes of whole numbers have no room between them: 1, 2–4, 5–9. */
export function ranges(lang: Language, unit: string, from: readonly number[], max: number): string[] {
  const c = analyticsDict[lang];
  return from.map((a, i) => {
    const next = from[i + 1];
    const b = next === undefined ? max : unit === 'count' ? next - 1 : next;
    return b <= a ? bound(lang, a) : unit === 'count' ? `${bound(lang, a)}–${bound(lang, b)}` : c.range(bound(lang, a), bound(lang, b));
  });
}
