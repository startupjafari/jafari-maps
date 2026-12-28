import type { Padding } from '@jafari/maps';
import { isPhone } from '../../lib/media';

/* Where the other world stands: one place for a size of the window, whatever is open. The engine puts it into the upper right corner
   of what the padding leaves free, crates/mapengine/src/engine/company.rs; the numbers are of there. */
const [WHOLE, SHARE, EDGE] = [0.4, 0.075, 16];
/** The Earth is larger than the Moon, and the place must do for both. */
const EARTH = 1.3;
const [MOST, LEAST] = [62, 22];
/** The zoom buttons with their margins. */
const BUTTONS = 68;

const px = (name: string) => parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name)) || 0;

/** The largest ball that stands in the corner clear of the whole globe; 0: none does. */
export function sizeIn(width: number, height: number, p: Required<Padding>): number {
  const globe = WHOLE * Math.min(width, height);
  for (let base = MOST; base >= LEAST; base--) {
    const r = base * EARTH;
    const [x, y] = [width - p.right - EDGE - r - width / 2, height / 2 - p.top - EDGE - r];
    if (Math.hypot(x, y) - r - globe >= Math.max(8, r * 0.2)) return base;
  }
  return 0;
}

/** Between the sheets of the left and the results of the search where there is room for it; else at the right edge, where only the results come over it. */
export function ballPadding(width = innerWidth, height = innerHeight): Required<Padding> {
  // On a phone it is under the language and the account, and a sheet comes over all of the map.
  if (isPhone()) return { top: 102, right: 0, bottom: 0, left: 0 };
  const gap = px('--gap');
  const left = px('--sheet-w') + 2 * gap;
  const top = 76;
  const among = { top, right: px('--search-w') + 2 * gap, bottom: 0, left };
  const base = sizeIn(width, height, among);
  // The engine takes the size from the shorter free side: the rest of the height is not offered to it.
  if (base) return { ...among, bottom: Math.max(0, Math.floor(height - top - base / SHARE)) };
  return { ...among, right: BUTTONS };
}
