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

const HOUR = 3600;
/** Milliseconds before the catalogue is asked for again. Without one there is not a single layer, so also a server that is busy or
 *  out of reach is asked soon, but later each time and never before it wants to be; `spread` 0..1 keeps the clients apart. */
export function catalogTry(e: ApiError, tries: number, known: boolean, spread = Math.random()): number {
  const passing = e.code === 'preparing' || (!known && (e.status >= 500 || e.status === 429 || e.code === 'offline'));
  const pause = (passing && PAUSES[tries]) || 60;
  return Math.max(pause * (1 + spread / 4), Math.min(HOUR, e.retryAfter ?? 0)) * 1000;
}
