import type { JafariMap } from '@jafari/maps';
import { isPhone } from '../../lib/media';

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
/** Of the height of a phone, and what lies below the card while something is shown: as in nano.css. */
const [CARD, BELOW, LINE] = [0.46, 124, 290];
/** The room of the words of a show, or before the first request. */
export function roomFor(what: 'words' | 'line') {
  return { left: panelRoom(), bottom: !isPhone() ? 0 : what === 'words' ? Math.round(innerHeight * CARD + BELOW) : LINE };
}

/** On a phone what is shown stands above the card, however tall this one is. */
export function standClear(map: JafariMap) {
  const panel = document.querySelector('.nano__panel');
  const area = document.getElementById('map');
  if (!panel || !area || !isPhone()) return;
  const free = area.getBoundingClientRect().bottom - panel.getBoundingClientRect().top;
  makeRoom(map, { bottom: Math.round(Math.min(area.clientHeight * 0.8, Math.max(0, free))) });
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
