import { go } from '../../lib/nav';
import { createStore } from '../../lib/store';

/** A credit on the map is short; its full text is in "About", and the sheet scrolls to it. */
export type CreditId = 'terrain-credit' | 'layer-credit';
export const creditAsked = createStore<{ asked: CreditId | null }>({ asked: null });
export const openCredit = (asked: CreditId) => {
  creditAsked.set({ asked });
  go({ panel: 'about' });
};
export const openTerrainCredit = () => openCredit('terrain-credit');
