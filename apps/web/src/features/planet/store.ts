import { nav, refine } from '../../lib/nav';
import type { BodyLayer } from './api';

/** Layers over the base at once; every one of them is as large as the whole picture for the graphics card. */
export const MOST_LAYERS = 5;

export const setAll = (layers: Record<string, number | null>) => refine({ bodyLayers: layers });
/* What of the missions is on the map stands in the address beside the layers. */
export const [LANDINGS, TRACKS] = ['landings', 'tracks'];
export const orbitKey = (id: string) => `orbit-${id}`;
export const turn = (ids: readonly string[], on: boolean) => {
  const now = nav.get().bodyLayers;
  if (ids.every((id) => id in now === on)) return;
  setAll(on ? { ...now, ...Object.fromEntries(ids.map((id) => [id, now[id] ?? null])) } : Object.fromEntries(Object.entries(now).filter(([id]) => !ids.includes(id))));
};
/** One base for another; what lies over it stays. */
export const putBase = (l: BodyLayer, all: readonly BodyLayer[]) => setAll({ [l.id]: null, ...Object.fromEntries(Object.entries(nav.get().bodyLayers).filter(([id]) => !all.some((x) => x.base && x.id === id))) });
export const putOn = (l: BodyLayer) => setAll({ ...nav.get().bodyLayers, [l.id]: null });
export const putAway = (id: string) => setAll(Object.fromEntries(Object.entries(nav.get().bodyLayers).filter(([x]) => x !== id)));
export const setOpacity = (id: string, share: number) => setAll({ ...nav.get().bodyLayers, [id]: Math.round(share * 100) });
/** One step nearer to the eye or farther from it; `over`: what lies over the base, from the lowest up. */
export function lift(over: readonly string[], id: string, by: 1 | -1) {
  const from = over.indexOf(id);
  const other = over[from + by];
  if (from < 0 || other === undefined) return;
  const chosen = nav.get().bodyLayers;
  const next = over.with(from, other).with(from + by, id);
  setAll(Object.fromEntries([...Object.keys(chosen).filter((x) => !over.includes(x)), ...next].map((x) => [x, chosen[x] ?? null])));
}
