import type { LngLat } from '@jafari/maps';
import { placeAt, type Track, until } from './ephemeris';
import { skyAt } from './geo';

/** The Sun is half a degree wide: from here down not a point of it is above a level horizon. */
export const EDGE = -0.27;
const HOUR = 3_600_000;
/** Two days of the Moon. Near a pole the Sun may stay up or down for longer. */
export const AHEAD = 60;

export interface SunTimes {
  rise: number | null;
  set: number | null;
  /** Where the tables end, if that is sooner than `AHEAD` days. */
  ended: number | null;
}
/** When the edge of the Sun crosses a level horizon next, ms. The Sun moves half a degree in an hour there, so an hour is a fair step. */
export function sunTimes(sun: Track, p: LngLat, from: number): SunTimes | null {
  const up = (at: number): number | null => {
    const s = placeAt(sun, at);
    return s && skyAt(p, s.position).elevation - EDGE;
  };
  let was = up(from);
  if (was === null) return null;
  const out: SunTimes = { rise: null, set: null, ended: null };
  for (let h = 1; h <= AHEAD * 24 && (out.rise === null || out.set === null); h++) {
    const now = up(from + h * HOUR);
    if (now === null) {
      out.ended = until(sun);
      break;
    }
    const what = was <= 0 && now > 0 ? 'rise' : was > 0 && now <= 0 ? 'set' : null;
    // Between two hours the height goes evenly.
    if (what) out[what] ??= from + (h - 1 + was / (was - now)) * HOUR;
    was = now;
  }
  return out;
}
