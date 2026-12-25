import { go, nav } from '../lib/nav';

export function closePanel() {
  const { panel } = nav.get();
  go({ panel: null, object: null, thing: null, here: null, flyer: null });
  // Focus must not fall to the page body with the sheet it was in.
  (document.getElementById(`mode-${panel}`) ?? document.querySelector<HTMLElement>('#map [tabindex]'))?.focus({ preventScroll: true });
}
