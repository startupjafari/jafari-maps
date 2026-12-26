import type { JafariMap } from '@jafari/maps';
import { isPhone } from '../../lib/media';
import { mapArea } from '../../map/controller';

/** The part of the map under the words, px: what is shown stands in the middle of the rest. */
export let taken = { left: 0, bottom: 0 };
/** The same on its way there. */
let now = taken;
let easing = 0;

/** The words stand in a panel on the left, as wide as the sheets there; on a phone over the lower part. */
export function panelRoom(): number {
  const css = getComputedStyle(document.documentElement);
  return isPhone() ? 0 : parseFloat(css.getPropertyValue('--sheet-w')) + 2 * parseFloat(css.getPropertyValue('--gap'));
}
/** The room of the words of a show, or only of the line to ask in. */
export function roomFor(what: 'words' | 'line') {
  const left = what === 'words' ? panelRoom() : 0;
  return { left, bottom: left ? 0 : Math.round(mapArea().height * (isPhone() ? 0.34 : 0.26)) };
}

/** `ms`: the map slides aside instead of jumping. */
export function makeRoom(map: JafariMap, to: { left?: number; bottom?: number }, ms = 0) {
  cancelAnimationFrame(easing);
  const from = now;
  taken = { left: 0, bottom: 0, ...to };
  const start = performance.now();
  const step = (at: number) => {
    const t = ms ? Math.min(1, Math.max(0, (at - start) / ms)) : 1;
    const k = t * t * (3 - 2 * t);
    now = { left: from.left + (taken.left - from.left) * k, bottom: from.bottom + (taken.bottom - from.bottom) * k };
    map.setPadding(now);
    if (t < 1) easing = requestAnimationFrame(step);
  };
  step(start);
}
