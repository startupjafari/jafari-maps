import type { LngLat } from '@jafari/maps';
import type { DayAsk } from './day-words';

/* The clock of a round: hours, days, and when each place is reached. */

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
export const USUAL = { leave: 9 * 60, until: 18 * 60, stay: 30 } as const;

/** Hours ahead of UTC at a place. The clock of the reader where it fits, otherwise what the longitude says. */
export function zoneAt([lon]: LngLat, now: number, mine = -new Date(now).getTimezoneOffset() / 60): { hours: number; guessed: boolean } {
  const x = ((lon + 540) % 360) - 180;
  return Math.abs(mine - x / 15) <= 1.6 ? { hours: mine, guessed: false } : { hours: Math.round(x / 15), guessed: true };
}

export interface Window {
  /** The moments themselves, ms. */
  from: number;
  to: number;
  /** From today. */
  ahead: number;
}
/** When the day of the round begins and ends. An hour that is over today is that of tomorrow, unless today was asked for. */
export function windowOf(ask: Pick<DayAsk, 'leave' | 'until' | 'day'>, now: number, zone: number): Window {
  const local = now + zone * HOUR;
  const midnight = Math.floor(local / DAY) * DAY;
  let leave = ask.leave ?? (ask.until !== null && ask.until <= USUAL.leave ? Math.max(0, ask.until - 9 * 60) : USUAL.leave);
  let ahead = 0;
  if (ask.day && 'week' in ask.day) ahead = (ask.day.week - new Date(local).getUTCDay() + 7) % 7;
  else if (ask.day) ahead = ask.day.ahead;
  const over = midnight + ahead * DAY + leave * MINUTE < local;
  if (over && ask.day && 'week' in ask.day) ahead += 7;
  else if (over && !ask.day) ahead += 1;
  // Today, but late: off in a quarter of an hour.
  else if (over && ask.leave === null) leave = Math.ceil((local - midnight) / MINUTE / 15) * 15;
  let until = ask.until ?? (leave < 17 * 60 ? USUAL.until : leave + 9 * 60);
  if (until <= leave) until += 24 * 60;
  const from = midnight + ahead * DAY - zone * HOUR;
  return { from: from + leave * MINUTE, to: from + until * MINUTE, ahead };
}
export const clockAt = (at: number, zone: number) => new Date(at + zone * HOUR).toISOString().slice(11, 16);
/** Midnights between two moments. */
export const nights = (from: number, to: number, zone: number) => Math.floor((to + zone * HOUR) / DAY) - Math.floor((from + zone * HOUR) / DAY);

export interface Leg {
  distance: number;
  duration: number;
}
export interface Visit {
  /** The number of the place in the question. */
  place: number;
  arrive: number;
  leave: number;
  /** The way to it; the first place has none. */
  leg: Leg | null;
}
/** `idle`: nobody stays at the first one. Whole minutes, as they are shown: what is seen adds up. */
export function timesOf(order: readonly number[], legs: readonly Leg[], from: number, stay: number, idle: boolean): Visit[] {
  let at = from;
  return order.map((place, i) => {
    const leg = i ? legs[i - 1]! : null;
    if (leg) at += Math.ceil(leg.duration / 60) * MINUTE;
    const arrive = at;
    if (i || !idle) at += stay * MINUTE;
    return { place, arrive, leave: at, leg };
  });
}
