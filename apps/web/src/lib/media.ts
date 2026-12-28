import { useSyncExternalStore } from 'react';

const phone = matchMedia('(max-width: 719px)');
/** The tools and the search field share the width here: one more tool would leave the field too short for a name. */
const narrow = matchMedia('(max-width: 1139px)');
const useMedia = (m: MediaQueryList) =>
  useSyncExternalStore(
    (f) => {
      m.addEventListener('change', f);
      return () => m.removeEventListener('change', f);
    },
    () => m.matches,
  );
export const isPhone = () => phone.matches;
export const usePhone = () => useMedia(phone);
export const useNarrow = () => useMedia(narrow);

/** On a closed network the browser may say that there is no connection at all, while the server is right here: it is asked. */
let reached = true;
let watching = 0;
const told = new Set<() => void>();
async function ask() {
  const now = navigator.onLine || (await fetch('/api/v1/auth/status', { cache: 'no-store' }).then((r) => r.status < 500, () => false));
  if (now !== reached) {
    reached = now;
    for (const f of told) f();
  }
}
export function followServer(f: () => void) {
  told.add(f);
  if (told.size === 1) {
    addEventListener('online', ask);
    addEventListener('offline', ask);
    watching = window.setInterval(() => void (navigator.onLine && reached ? undefined : ask()), 5000);
    void ask();
  }
  return () => {
    told.delete(f);
    if (told.size) return;
    removeEventListener('online', ask);
    removeEventListener('offline', ask);
    clearInterval(watching);
  };
}
export const isReached = () => reached;
export const useOnline = () => useSyncExternalStore(followServer, isReached);

/** How many letters may follow the names every map has, so that the credit keeps to one line, and to two on a phone. */
export const creditRoom = (width: number) => (width < 720 ? (width < 360 ? 12 : 24) : Math.min(64, Math.floor((width - (width < 860 ? 620 : 710)) / 6.5)));
export const useCreditRoom = () =>
  useSyncExternalStore(
    (f) => {
      addEventListener('resize', f);
      return () => removeEventListener('resize', f);
    },
    () => creditRoom(innerWidth),
  );
