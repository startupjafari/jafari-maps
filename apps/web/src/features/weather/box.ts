import type { Bounds } from '@jafari/maps';
import { onEarth } from '../../lib/geo';

/** The part of the window the model has. `null`: none of it. Either may lie beyond the 180th meridian. */
export function within(window: Bounds, model: Bounds): Bounds | null {
  if (window[2] - window[0] >= 360) return model;
  if (model[2] - model[0] >= 360) return [window[0], Math.max(window[1], model[1]), window[2], Math.min(window[3], model[3])];
  const [w, s, e, n] = onEarth(window);
  for (const turn of [0, 360, -360]) {
    const b: Bounds = [Math.max(w, model[0] + turn), Math.max(s, model[1]), Math.min(e, model[2] + turn), Math.min(n, model[3])];
    if (b[0] < b[2] && b[1] < b[3]) return onEarth(b);
  }
  return null;
}
