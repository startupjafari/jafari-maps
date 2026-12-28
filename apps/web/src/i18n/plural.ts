import type { Language } from '@jafari/maps';

type Forms = Partial<Record<Intl.LDMLPluralRule, string>> & { other: string };
const cache = new Map<string, unknown>();
const memo = <T>(key: string, make: () => T): T => {
  if (!cache.has(key)) cache.set(key, make());
  return cache.get(key) as T;
};

/** Chromium ships no Kazakh number data and would print "1.5"; Russian writes
 *  numbers by the same rules (decimal comma, non-breaking space). */
const numberLocale = (l: Language) => (l === 'kk' ? 'ru' : l);

/** Without a minus before a nought: −0.4 is 0. */
export const num = (l: Language, n: number, digits = 0, min = 0) =>
  memo(`n${l}${digits}${min}`, () => new Intl.NumberFormat(numberLocale(l), { maximumFractionDigits: digits, minimumFractionDigits: min, signDisplay: 'negative' })).format(n);

export const plural = (l: Language, n: number, forms: Forms) =>
  `${num(l, n)}\u00A0${forms[memo(`p${l}`, () => new Intl.PluralRules(l)).select(n)] ?? forms.other}`;

export const date = (l: Language, iso: string | number, time = false) => {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '—';
  // Chromium ships no Kazakh month names, and "2026 M12 22" is worse than digits.
  const kk = l === 'kk';
  return memo(
    `d${l}${time}`,
    () =>
      new Intl.DateTimeFormat(kk ? 'ru' : l, {
        day: 'numeric',
        month: kk ? '2-digit' : 'short',
        year: 'numeric',
        ...(time ? { hour: '2-digit', minute: '2-digit' } : {}),
      }),
  ).format(d);
};

/** "24 Dec, 17:00": without the year, for times of these days. */
export const dayTime = (l: Language, ms: number) =>
  memo(`t${l}`, () => new Intl.DateTimeFormat(l === 'kk' ? 'ru' : l, { day: 'numeric', month: l === 'kk' ? '2-digit' : 'short', hour: '2-digit', minute: '2-digit' })).format(ms);
