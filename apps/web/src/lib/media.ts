import { useSyncExternalStore } from 'react';

const phone = matchMedia('(max-width: 719px)');
export const isPhone = () => phone.matches;
export const usePhone = () =>
  useSyncExternalStore(
    (f) => {
      phone.addEventListener('change', f);
      return () => phone.removeEventListener('change', f);
    },
    () => phone.matches,
  );
export const useOnline = () =>
  useSyncExternalStore(
    (f) => {
      addEventListener('online', f);
      addEventListener('offline', f);
      return () => {
        removeEventListener('online', f);
        removeEventListener('offline', f);
      };
    },
    () => navigator.onLine,
  );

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
