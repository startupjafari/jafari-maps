import { ApiError } from './api';

/** Seconds before each new request while the server prepares its data: over three minutes in all. */
export const PAUSES = [2, 4, 8, 15, 30, 45, 60, 60];
/** A server that wants to be left alone for longer is asked by the reader only. */
const PATIENCE = 300;
/** A limit that ends so soon is waited for in silence, a few times. */
const MOMENT = 10;
const MOMENTS = 3;

/** The server named a short time after which it answers again: the reader need not press anything. */
export const isMoment = (e: unknown): e is ApiError => e instanceof ApiError && e.code === 'rate_limited' && e.retryAfter !== null && e.retryAfter <= MOMENT;

/** Milliseconds before the next try by itself, `null` when there is none. Only `preparing` is worth
 *  it, and a limit that ends in seconds: a server that is overloaded must not be asked more often. */
export function nextTry(e: unknown, tries: number): number | null {
  if (isMoment(e)) return tries < MOMENTS ? e.retryAfter! * 1000 : null;
  if (!(e instanceof ApiError) || e.code !== 'preparing') return null;
  const pause = PAUSES[tries];
  if (pause === undefined || (e.retryAfter ?? 0) > PATIENCE) return null;
  return Math.max(pause, e.retryAfter ?? 0) * 1000;
}

const HOUR = 3600;
/** Milliseconds before the catalogue is asked for again. Without one there is not a single layer, so also a server that is busy or
 *  out of reach is asked soon, but later each time and never before it wants to be; `spread` 0..1 keeps the clients apart. */
export function catalogTry(e: ApiError, tries: number, known: boolean, spread = Math.random()): number {
  const passing = e.code === 'preparing' || (!known && (e.status >= 500 || e.status === 429 || e.code === 'offline'));
  const pause = (passing && PAUSES[tries]) || 60;
  return Math.max(pause * (1 + spread / 4), Math.min(HOUR, e.retryAfter ?? 0)) * 1000;
}

/** Milliseconds before the marks are asked for again, `null` when not by itself. An answer that ran out of time has left what it read
 *  in memory, so the next one is quick: it is asked for soon, then ever more seldom. Other failures wait 20 s or longer. */
export function marksTry(e: ApiError, tries: number, spread = Math.random()): number | null {
  if (e.code === 'preparing') return nextTry(e, tries);
  const pause = e.code === 'timeout' ? Math.min(20, 5 * 2 ** tries) * (1 + spread / 4) : 20;
  return Math.max(pause, e.retryAfter ?? 0) * 1000;
}
