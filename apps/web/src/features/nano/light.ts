import { type LngLat, sunAt } from '@jafari/maps';

export type Light = 'night' | 'day' | 'sunset' | 'sunrise';

const STEP = 600_000;
const STEPS = 144;
/** The Sun gives no light to the sky below this, degrees. */
const DARK = -18;
/** From here the light is that of a day and not of a morning. */
const HIGH = 35;

/** The next time within a day when a place has this light. Where the Sun does not set or rise in this season, the time that is nearest to it. */
export function hourOf(light: Light, at: LngLat, now = Date.now()): Date {
  const heights = Array.from({ length: STEPS + 1 }, (_, i) => sunAt(new Date(now + i * STEP)).elevation(at));
  const [low, high] = [Math.min(...heights), Math.max(...heights)];
  let i: number;
  if (light === 'night') i = heights.findIndex((h) => h <= Math.max(low + 3, DARK));
  else if (light === 'day') i = heights.findIndex((h) => h >= Math.min(high - 3, HIGH));
  else {
    const down = light === 'sunset' ? 1 : -1;
    // A little above the horizon: there the shadows are long and the ground is still lit.
    i = heights.findIndex((h, n) => n > 0 && (heights[n - 1]! - 3) * down > 0 && (h - 3) * down <= 0);
    if (i < 0) i = heights.reduce((best, h, n) => (Math.abs(h) < Math.abs(heights[best]!) ? n : best), 0);
  }
  return new Date(now + i * STEP);
}
