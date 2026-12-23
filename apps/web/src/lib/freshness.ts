import type { Language } from '@jafari/maps';
import { date } from '../i18n/plural';
import type { Dict } from '../i18n/ru';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** Milliseconds from RFC 3339 or from seconds since 1970; `null` for anything else. */
export function timeOf(v: unknown): number | null {
  const ms = typeof v === 'number' ? v * 1000 : typeof v === 'string' && v ? Date.parse(v) : NaN;
  return Number.isFinite(ms) ? ms : null;
}

/** "5 minutes ago", "in 3 hours"; far away — the date, which says more than "412 days". */
export function relative(ms: number, t: Dict, lang: Language, now = Date.now()): string {
  const c = t.catalog;
  const d = Math.abs(now - ms);
  if (d < MINUTE) return c.now;
  const words = ms > now ? c.ahead : c.ago;
  if (d < 59.5 * MINUTE) return words.min(Math.round(d / MINUTE));
  if (d < 47.5 * HOUR) return words.h(Math.round(d / HOUR));
  if (d < 30 * DAY) return words.d(Math.round(d / DAY));
  return date(lang, ms);
}

/** Data of a whole day, not of its first minute: it has no hour, and "39 hours ago" would be false. */
export const isDay = (ms: number) => ms % DAY === 0;

/** The local time of the reader, exact to the minute. */
export const exact = (ms: number, lang: Language) => date(lang, ms, !isDay(ms));
