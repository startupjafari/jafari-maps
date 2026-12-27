import type { LngLat } from '@jafari/maps';
import type { Avoid, Profile } from '../../lib/api';
import { EMPTY, go, MAX_POINTS, nav, refine } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';

/** Names the user saw when choosing a point. The address keeps coordinates
 *  only, so after a reload names come from the route's own waypoints. */
const key = (p: LngLat) => `${p[1].toFixed(5)},${p[0].toFixed(5)}`;
const labels = createStore<{ map: Readonly<Record<string, string>> }>({ map: {} });
export const useLabels = () => {
  const map = useStore(labels, (s) => s.map);
  return (p: LngLat) => map[key(p)];
};
export const setLabel = (p: LngLat, text: string) => labels.set({ map: { ...labels.get().map, [key(p)]: text } });

export const letter = (i: number) => String.fromCharCode(65 + i);

export const setPoints = (via: (LngLat | null)[], push = false) => {
  const next = via.length >= 2 ? via : [...via, ...Array<null>(2 - via.length).fill(null)];
  (push ? go : refine)({ via: next, alt: 0, panel: 'route' });
};

/** Puts a chosen point into the trip and opens the route sheet. */
export function routeWith(role: 'from' | 'to' | 'via', p: LngLat, label?: string) {
  if (label) setLabel(p, label);
  let via = [...nav.get().via];
  if (role === 'from') via[0] = p;
  else if (role === 'to') via[via.length - 1] = p;
  else if (via.length < MAX_POINTS) via.splice(via.length - 1, 0, p);
  via = via.length > 2 ? via.filter((x, i) => x || i === 0 || i === via.length - 1) : via;
  setPoints(via, true);
}

export const reorder = <T>(list: readonly T[], from: number, to: number): T[] => {
  const next = [...list];
  const [x] = next.splice(from, 1);
  if (x !== undefined) next.splice(to, 0, x);
  return next;
};

/** What the choice means for this way to travel: routes on foot and by bicycle have no motorways and tolls anyway. The choice itself waits for the car. */
export const avoidable = (profile: Profile, avoid: readonly Avoid[]): Avoid[] => avoid.filter((a) => (a !== 'motorway' && a !== 'toll') || profile === 'car' || profile === 'truck');

export const resetRoute = () => refine({ via: EMPTY.via, avoid: EMPTY.avoid, vehicle: EMPTY.vehicle, alt: 0 });
