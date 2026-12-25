import type { Language } from '@jafari/maps';
import { date, dayTime } from '../i18n/plural';
import type { SpaceDict } from '../i18n/space';
import { timeOf } from './freshness';
import { isObject } from './storage';

const PRECISIONS = ['second', 'minute', 'hour', 'day', 'week', 'month', 'quarter', 'half_year', 'year', 'fiscal_year', 'decade'] as const;
export type Precision = (typeof PRECISIONS)[number];
/** Something with a time to come, as exactly as the source knows it. */
export interface Planned {
  at: number;
  precision: Precision | null;
  /** It has happened, whatever the clock says. */
  over: boolean;
}

export function readPlanned(v: unknown): Planned | null {
  const at = isObject(v) ? timeOf(v.at) : null;
  return at === null || !isObject(v) ? null : { at, precision: PRECISIONS.find((p) => p === v.precision) ?? null, over: v.over === true };
}

export const isExact = (p: Planned) => p.precision === 'second' || p.precision === 'minute';

/** Parts of a time that nobody knows are not shown. Days and longer are of UTC, as the source counts them. */
export function plannedText(p: Planned, c: SpaceDict, lang: Language): string {
  const d = new Date(p.at);
  const [y, m] = [d.getUTCFullYear(), d.getUTCMonth()];
  // The same day for every reader: noon is on it nearly everywhere, and the hour is not shown.
  const day = () => date(lang, new Date(y, m, d.getUTCDate(), 12).getTime());
  switch (p.precision) {
    case 'second':
    case 'minute':
      return date(lang, p.at, true);
    case 'hour':
      return c.about(date(lang, p.at, true));
    case 'week':
      return c.about(day());
    case 'month':
      return c.month(c.months[m]!, y);
    case 'quarter':
      return c.quarter(Math.floor(m / 3) + 1, y);
    case 'half_year':
      return c.half(m < 6 ? 1 : 2, y);
    case 'year':
      return c.year(y);
    case 'fiscal_year':
      return c.fiscal(y);
    case 'decade':
      return c.decade(y - (y % 10));
    // Not told: not more than the day.
    default:
      return day();
  }
}

/** "2 days 04:12:33". */
export function countdown(ms: number, c: SpaceDict): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const two = (n: number) => String(n).padStart(2, '0');
  const days = Math.floor(s / 86400);
  return `${days ? `${c.days(days)} ` : ''}${two(Math.floor(s / 3600) % 24)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}

const FIELDS = ['calm', 'restless', 'storm'] as const;
export interface StormWindow {
  from: number;
  field: (typeof FIELDS)[number];
  storm: number | null;
  /** Not from measurements, even if it is for now. */
  predicted: boolean;
}
export interface Storms {
  now: StormWindow | null;
  ahead: StormWindow[];
}
const windowOf = (v: unknown): StormWindow | null => {
  const from = isObject(v) ? timeOf(v.from) : null;
  const field = isObject(v) ? FIELDS.find((f) => f === v.field) : undefined;
  return from === null || !field || !isObject(v) ? null : { from, field, storm: typeof v.storm === 'number' ? v.storm : null, predicted: v.predicted === true };
};
export function readStorms(v: unknown): Storms {
  const o = isObject(v) ? v : {};
  return { now: windowOf(o.now), ahead: (Array.isArray(o.ahead) ? o.ahead : []).flatMap((x) => windowOf(x) ?? []) };
}

export const fieldText = (w: StormWindow, c: SpaceDict) => (w.storm ? c.storm(w.storm) : c.field[w.field]);
/** The coming days in a few words: the strongest storm and when it begins, or that there is none. */
export function aheadText(ahead: readonly StormWindow[], c: SpaceDict, lang: Language): string {
  const top = ahead.reduce<StormWindow | null>((a, b) => (!a || (b.storm ?? 0) > (a.storm ?? 0) ? b : a), null);
  if (!top) return '';
  if (top.storm) return c.strongest(c.storm(top.storm), dayTime(lang, top.from));
  return ahead.some((w) => w.field !== 'calm') ? c.quiet.restless : c.quiet.calm;
}
