import type { Place } from './facts';
import { mapState } from '../../map/controller';
import { nano, START } from './store';

/** Opens the line to ask in. Light: the show itself is loaded with the first press. */
export const openNano = () => nano.set({ ...START, open: true });

/** A report about a place, from a card or after a show. */
export async function reportOf(place: Place) {
  const [{ leaveShow, lift }, { reportAbout }, { dropReport }, { go }] = await Promise.all([import('./show'), import('../report/make'), import('../report/store'), import('../../lib/nav')]);
  leaveShow();
  dropReport();
  const mine = new AbortController();
  nano.set({ ...START, open: true, phase: 'show' });
  go({ panel: null });
  const { map } = mapState.get();
  if (map) lift(map, 'line');
  document.documentElement.toggleAttribute('data-show', true);
  const off = nano.subscribe(() => !nano.get().open && mine.abort());
  try {
    await reportAbout(place, mine.signal);
  } finally {
    off();
    document.documentElement.toggleAttribute('data-show', false);
  }
}
