import type { Bounds } from '@jafari/maps';
import { load, save } from '../../lib/storage';
import { settings } from '../../lib/settings';
import { createStore, useStore } from '../../lib/store';

interface State {
  /** What is in the field now; `nav.q` is what was submitted. */
  text: string;
  /** The field has focus, or the list under the finger is being used. */
  typing: boolean;
  /** Highlighted option, -1 for none. */
  active: number;
  /** Results are limited to this area; null searches the whole dataset. */
  area: Bounds | null;
}
export const searchUi = createStore<State>({ text: '', typing: false, active: -1, area: null });
export const useSearchUi = <R>(select: (s: State) => R) => useStore(searchUi, select);

const strings = (v: unknown): v is string[] => Array.isArray(v) && v.every((x) => typeof x === 'string');
export const recents = createStore<{ list: string[] }>({ list: load('recent', strings, []) });
export const useRecents = () => useStore(recents, (s) => s.list);

export function remember(q: string) {
  if (!settings.get().recent || q.length < 2) return;
  const list = [q, ...recents.get().list.filter((x) => x.toLowerCase() !== q.toLowerCase())].slice(0, 8);
  recents.set({ list });
  save('recent', list);
}
export function forget() {
  recents.set({ list: [] });
  save('recent', null);
}
settings.subscribe(() => {
  if (!settings.get().recent && recents.get().list.length) forget();
});
