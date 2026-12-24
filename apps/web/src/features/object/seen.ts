import type { LngLat } from '@jafari/maps';

/** Where objects were found last. In the world of many countries an id alone does not tell whose it is. */
const places = new Map<string, LngLat>();
const MOST = 500;

export function sawAt(id: string, at: LngLat) {
  places.delete(id);
  places.set(id, at);
  if (places.size > MOST) places.delete(places.keys().next().value!);
}
export const whereSeen = (id: string) => places.get(id);
