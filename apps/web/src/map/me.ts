import type { LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { t } from '../i18n';
import { createStore, useStore } from '../lib/store';

/** The position is asked for only when a button is pressed, is kept in memory
 *  and is never sent anywhere except as a point of a route the user asks for
 *  or, on the way, as the start of a new one, and to ten kilometres in the card
 *  of a satellite, to our own server, for when it passes. */
interface Me {
  position: LngLat | null;
  accuracy: number;
}
const me = createStore<Me>({ position: null, accuracy: 0 });
/** Only when it is known already: nobody is asked. */
export const whereAmI = () => me.get().position;
export const useMe = <R>(select: (s: Me) => R) => useStore(me, select);

/** Only when it is known already: nobody is asked. */
export const whereMe = () => me.get().position;
export const setMe = (position: LngLat, accuracy: number) => me.set({ position, accuracy });

export function locate(): Promise<LngLat | null> {
  const d = t().geolocation;
  if (!isSecureContext || !navigator.geolocation) {
    toast(isSecureContext ? d.unavailable : d.insecure, { tone: 'error' });
    return Promise.resolve(null);
  }
  return new Promise((resolve) =>
    navigator.geolocation.getCurrentPosition(
      ({ coords }) => {
        const position: LngLat = [coords.longitude, coords.latitude];
        me.set({ position, accuracy: coords.accuracy });
        resolve(position);
      },
      (e) => {
        toast(e.code === e.PERMISSION_DENIED ? d.denied : d.unavailable, { tone: 'error' });
        resolve(null);
      },
      { enableHighAccuracy: true, timeout: 12_000, maximumAge: 30_000 },
    ),
  );
}
