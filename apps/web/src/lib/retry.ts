import { ApiError } from './api';

/** Seconds before each new request while the server prepares its data: over three minutes in all. */
export const PAUSES = [2, 4, 8, 15, 30, 45, 60, 60];
/** A server that wants to be left alone for longer is asked by the reader only. */
const PATIENCE = 300;

/** Milliseconds before the next try by itself, `null` when there is none. Only `preparing` is worth
 *  it: a server that is overloaded or limits its clients must not be asked more often. */
export function nextTry(e: unknown, tries: number): number | null {
  if (!(e instanceof ApiError) || e.code !== 'preparing') return null;
  const pause = PAUSES[tries];
  if (pause === undefined || (e.retryAfter ?? 0) > PATIENCE) return null;
  return Math.max(pause, e.retryAfter ?? 0) * 1000;
}
