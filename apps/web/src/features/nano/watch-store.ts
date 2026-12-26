import type { LngLat } from '@jafari/maps';
import { newId } from '../../lib/id';
import { isLngLat, isObject, load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import type { Hazard } from './mine-events';

/* What is watched: in this browser, and the rules on the server that were made here. Only what somebody has pressed "save" for is kept. */

export interface Watching {
  id: string;
  name: string;
  hazards: Hazard[];
  /** `null`: the usual distance of each hazard. */
  km: number | null;
  magnitude: number | null;
  /** Rules on the server, which then does the looking; empty: this page does. */
  rules: string[];
  /** The own layer the rules are around. */
  layer: string | null;
  points: LngLat[];
  names: string[];
}
/** Something new near a place. */
export interface News {
  id: string;
  hazard: Hazard;
  title: string;
  text: string;
  at: LngLat;
}
const NAMES: readonly Hazard[] = ['quakes', 'fires', 'volcanoes', 'storms', 'air'];
export const MOST_WATCHES = 10;
export const MOST_POINTS = 5000;

const isWatching = (v: unknown): v is Watching =>
  isObject(v) && typeof v.id === 'string' && typeof v.name === 'string' && Array.isArray(v.hazards) && v.hazards.every((h) => NAMES.some((n) => n === h)) && (v.km === null || typeof v.km === 'number') && (v.magnitude === null || typeof v.magnitude === 'number') &&
  Array.isArray(v.rules) && v.rules.every((r) => typeof r === 'string') && (v.layer === null || typeof v.layer === 'string') && Array.isArray(v.points) && v.points.every(isLngLat) && Array.isArray(v.names) && v.names.every((n) => typeof n === 'string') && v.names.length === v.points.length;
const isList = (v: unknown): v is Watching[] => Array.isArray(v) && v.every(isWatching);
const isFlag = (v: unknown): v is boolean => typeof v === 'boolean';

interface State {
  list: Watching[];
  /** Notifications of the browser were asked for here. */
  notify: boolean;
  news: News[];
  /** What was pressed: a mark on the map. */
  spot: News | null;
  /** The brief of today waits: made by the server, or to be made here. */
  brief: 'server' | 'here' | null;
}
export const watch = createStore<State>({ list: load('nanoWatch', isList, []), notify: load('nanoNotify', isFlag, false), news: [], spot: null, brief: null });
export const useWatch = <R>(select: (s: State) => R) => useStore(watch, select);

/** `false`: the browser has no room or keeps nothing. */
export function addWatching(w: Omit<Watching, 'id'>): boolean {
  const list = [...watch.get().list, { ...w, id: newId() }];
  if (!save('nanoWatch', list)) return false;
  watch.set({ list });
  return true;
}
export function dropWatching(id: string) {
  const list = watch.get().list.filter((w) => w.id !== id);
  save('nanoWatch', list);
  watch.set({ list });
}
export function setNotify(on: boolean) {
  save('nanoNotify', on);
  watch.set({ notify: on });
}
export const tell = (news: readonly News[]) => watch.set({ news: [...news, ...watch.get().news].slice(0, 20) });
export const forget = (id?: string) => watch.set({ news: id ? watch.get().news.filter((n) => n.id !== id) : [], spot: null });
