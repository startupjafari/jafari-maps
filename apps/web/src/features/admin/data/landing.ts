import { go } from '../../../lib/nav';

/** A part of the updates that another page leads to; it is there only once the page is loaded. */
export type Landing = 'dc-packages' | 'dc-updates';
let wanted: Landing | null = null;

export function leadTo(id: Landing) {
  wanted = id;
  go({ admin: 'updates', source: null });
}
/** Once: the page opened later by itself starts from its top. */
export function land() {
  if (!wanted) return;
  const h = document.getElementById(wanted);
  if (!h) return;
  wanted = null;
  h.tabIndex = -1;
  h.scrollIntoView({ block: 'start' });
  h.focus({ preventScroll: true });
}
