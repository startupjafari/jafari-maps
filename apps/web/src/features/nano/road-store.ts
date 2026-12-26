import type { Avoid, Profile, Route } from '../../lib/api';
import { load, save, isObject } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import type { Point } from './day-find';
import type { Answer } from './turns';

/** The way that was told of last: "and on foot?" is about it. */
interface Road {
  answer: Answer | null;
  points: readonly Point[];
  profile: Profile;
  avoid: readonly Avoid[];
  route: Route | null;
}
export const road = createStore<Road>({ answer: null, points: [], profile: 'car', avoid: [], route: null });

/** What a car burns and what a litre costs: told by the person, for the map does not know it. Kept in this browser only. */
export interface Fuel {
  /** Litres for 100 km. */
  litres: number | null;
  price: number | null;
  money: string;
}
const isFuel = (v: unknown): v is Fuel => {
  const number = (x: unknown) => x === null || (typeof x === 'number' && x > 0 && x < 1e6);
  return isObject(v) && number(v.litres) && number(v.price) && typeof v.money === 'string';
};
export const fuel = createStore<Fuel>(load('nano-fuel', isFuel, { litres: null, price: null, money: '₸' }));
export const useFuel = <R>(select: (f: Fuel) => R) => useStore(fuel, select);
export function setFuel(p: Partial<Fuel>) {
  const next = { ...fuel.get(), ...p };
  save('nano-fuel', next);
  fuel.set(next);
}
/** Of so many metres; `null`: the person has not told what is needed for it. */
export const burnt = (metres: number, f: Fuel) => (f.litres === null ? null : { litres: (metres / 100_000) * f.litres, money: f.price === null ? null : (metres / 100_000) * f.litres * f.price });
