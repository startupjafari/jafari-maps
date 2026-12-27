import type { Profile } from '../../lib/api';
import { createStore } from '../../lib/store';
import type { Point } from './day-find';
import type { Window } from './fleet-words';

/** One vehicle with its places in their order, and when it was to be there, ms. */
export interface Course {
  start: Point;
  from: number;
  home: Point | null;
  stops: readonly { point: Point; arrive: number; leave: number; load: number; window: Window | null }[];
}
/** The round that was told of last: "we are 40 minutes late" is about it. */
interface Last {
  courses: readonly Course[];
  /** All have to be done by then, ms. */
  until: number;
  /** At each place, minutes. */
  stay: number;
  capacity: number | null;
  profile: Profile;
}
export const lastRound = createStore<Last>({ courses: [], until: 0, stay: 0, capacity: null, profile: 'car' });
