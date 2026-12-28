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

/** What was chosen in the search. The sheet that opens for it moves the map: only then it is known how large the thing is and what the sheet covers. */
let sought: LngLat | null = null;
export const seek = (p: LngLat) => void (sought = p);
/** Was it this place? Asked once. */
export function wasSought(p: LngLat): boolean {
  const it = sought !== null && Math.abs(sought[0] - p[0]) < 1e-3 && Math.abs(sought[1] - p[1]) < 1e-3;
  sought = null;
  return it;
}
