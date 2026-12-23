import { go } from '../../lib/nav';
import { createStore } from '../../lib/store';

/** "About" is wanted for the terrain credit: the sheet scrolls to it once. */
export const creditAsked = createStore({ asked: false });
export function openTerrainCredit() {
  creditAsked.set({ asked: true });
  go({ panel: 'about' });
}
