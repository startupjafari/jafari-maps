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
