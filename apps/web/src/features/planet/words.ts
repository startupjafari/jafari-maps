import type { Language } from '@jafari/maps';
import { t, useLang } from '../../i18n';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { makeFormat } from '../../i18n/quantities';
import { type BodyFact, type BodyLayer, say, type Words } from './api';

const minus = (s: string) => s.replace(/^-/, '\u2212');

const METRES = new Set(['m', 'м']);
/* Each stands twice: by a language, for those who are not components, and as a hook. */

/** A number of a source with its unit. Metres become kilometres where they are many. */
export const useAmount = () => amountOf(useLang());
export function amountOf(lang: Language) {
  const f = makeFormat(lang, t().units);
  return (v: number, unit: string | null | undefined, digits?: number) => {
    if (unit && METRES.has(unit) && Math.abs(v) >= 10_000) return minus(`${num(lang, v / 1000, Math.abs(v) < 100_000 ? 2 : 1)}\u00A0${unitName('km', lang)}`);
    if (unit === 'm2') return f.area(v);
    const d = digits ?? (Number.isInteger(v) ? 0 : Math.abs(v) >= 100 ? 0 : Math.abs(v) >= 1 ? 2 : 3);
    const u = unit ? unitName(unit, lang) : '';
    return `${minus(num(lang, v, d))}${u && u !== '%' ? `\u00A0${u}` : u && `\u00A0%`}`;
  };
}

/** What a layer says at a place: a kind by its code, or a number. */
export const useReading = () => readingOf(useLang());
export function readingOf(lang: Language) {
  const amount = amountOf(lang);
  return (l: BodyLayer, v: number): string => {
    if (l.legend?.kind === 'classes') {
      const found = l.legend.items.find((i) => Number(i.code) === v);
      return found ? say(found.names, lang, String(v)) : String(v);
    }
    return amount(v, l.values?.unit, l.values?.decimals);
  };
}

export const useFactText = () => factTextOf(useLang());
export function factTextOf(lang: Language) {
  const amount = amountOf(lang);
  return ({ value, unit }: BodyFact) => (typeof value === 'number' ? amount(value, unit) : typeof value === 'string' ? `${value}${unit ? `\u00A0${unitName(unit, lang)}` : ''}` : say(value as Words, lang));
}

/** "2009-07-13" as the day it is; "2014-03" as a month: no day is made up. */
export function useDay() {
  const lang = useLang();
  return (s: string): string => {
    // English readers disagree about the order of a day and a month.
    if (lang === 'en') return s.slice(0, 10);
    const m = /^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?/.exec(s);
    if (!m) return s;
    return [m[3], m[2], m[1]].filter(Boolean).join('.');
  };
}
