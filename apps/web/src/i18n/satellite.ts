import type { Language } from '@jafari/maps';
import type { Dated } from '../lib/catalog';

const ru = {
  months: ['январь', 'февраль', 'март', 'апрель', 'май', 'июнь', 'июль', 'август', 'сентябрь', 'октябрь', 'ноябрь', 'декабрь'],
  month: (m: string, y: number) => `${m} ${y}`,
  year: (y: number) => `${y} год`,
};
export type SatelliteDict = typeof ru;

const kk: SatelliteDict = {
  months: ['қаңтар', 'ақпан', 'наурыз', 'сәуір', 'мамыр', 'маусым', 'шілде', 'тамыз', 'қыркүйек', 'қазан', 'қараша', 'желтоқсан'],
  month: (m, y) => `${y} ж. ${m}`,
  year: (y) => `${y} жыл`,
};

const en: SatelliteDict = {
  months: ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'],
  month: (m, y) => `${m} ${y}`,
  year: (y) => `${y}`,
};

export const satelliteDict = { kk, ru, en };

/** The date of a picture as exact as it is: a mosaic of a month has no day. In UTC, as the source counts its days. */
export function pictureDate(lang: Language, ms: number, dated: Dated): string {
  const c = satelliteDict[lang];
  const d = new Date(ms);
  const y = d.getUTCFullYear();
  const m = d.getUTCMonth();
  // A year from this day on: it need not begin in January.
  if (dated === 'year') return m === 0 ? c.year(y) : `${c.month(c.months[m]!, y)} – ${c.month(c.months[m - 1]!, y + 1)}`;
  if (dated === 'month') return c.month(c.months[m]!, y);
  // Chromium has no Kazakh names of months.
  const kk = lang === 'kk';
  return new Intl.DateTimeFormat(kk ? 'ru' : lang, { day: 'numeric', month: kk ? '2-digit' : 'short', year: 'numeric', timeZone: 'UTC' }).format(d);
}
