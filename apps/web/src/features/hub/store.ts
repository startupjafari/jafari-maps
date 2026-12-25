import type { Bounds } from '@jafari/maps';
import { type HubFilter, NO_FILTER } from '../../lib/hub';
import { createStore, useStore } from '../../lib/store';

interface HubUi {
  filter: HubFilter;
  chosen: ReadonlySet<string>;
  /** The entry whose page is open. */
  open: string | null;
  /** An area is being chosen on the map; the window is closed meanwhile. */
  drawing: boolean;
  /** Sources asked for on this page: how it ended is told here. */
  ordered: readonly string[];
}
/** Outlives the window: the person leaves it to choose an area on the map. */
export const hubUi = createStore<HubUi>({ filter: NO_FILTER, chosen: new Set(), open: null, drawing: false, ordered: [] });
export const useHubUi = <R>(select: (s: HubUi) => R) => useStore(hubUi, select);

export const setFilter = (p: Partial<HubFilter>) => hubUi.set({ filter: { ...hubUi.get().filter, ...p } });
export function choose(ids: readonly string[], on: boolean) {
  const next = new Set(hubUi.get().chosen);
  for (const id of ids) on ? next.add(id) : next.delete(id);
  hubUi.set({ chosen: next });
}

const side = (v: number, [plus, minus]: readonly [string, string]) => `${Math.abs(v).toFixed(2)}° ${v < 0 ? minus : plus}`;
export const areaText = ([w, s, e, n]: Bounds) =>
  `${side(s, ['N', 'S'])} … ${side(n, ['N', 'S'])}, ${side(w, ['E', 'W'])} … ${side(e > 180 ? e - 360 : e, ['E', 'W'])}`;
