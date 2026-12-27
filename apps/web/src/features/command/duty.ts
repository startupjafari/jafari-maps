import { type LngLat } from '@jafari/maps';
import { api } from '../../lib/api';
import type { Names } from '../../lib/catalog';
import { timeOf } from '../../lib/freshness';
import { isLngLat, isObject } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { KINDS, type Kind, type Level, LEVELS } from './model';

/** The journal of those on duty and drills, docs/EVENTS.md. A drill is no event: it comes from another address and is always marked. */

export const DEEDS = ['acknowledged', 'note', 'drill_started', 'drill_ended'] as const;
export type Deed = (typeof DEEDS)[number];
export interface Entry {
  id: string;
  seq: number;
  at: number;
  by: string;
  action: Deed;
  text: string;
  drill: boolean;
  drillName: string;
  event: { kind: Kind; at: number; names: Names; position: LngLat; value: number | null } | null;
}
export interface Drill {
  id: string;
  name: string;
  kind: Kind;
  level: Level;
  position: LngLat;
  km: number;
  note: string;
  started: number;
  by: string;
  ended: number | null;
}
const list = (v: unknown) => (Array.isArray(v) ? v.filter(isObject) : []);
const text = (v: unknown) => (typeof v === 'string' ? v : '');
const kindOf = (v: unknown) => KINDS.find((k) => k === v);

export function readEntries(v: unknown): Entry[] {
  return list(isObject(v) ? v.entries : null).flatMap((e): Entry[] => {
    const [action, at] = [DEEDS.find((x) => x === e.action), timeOf(e.at)];
    if (!action || at === null) return [];
    const x = isObject(e.event) ? e.event : null;
    const [kind, when] = [kindOf(x?.kind), timeOf(x?.at)];
    const event = x && kind && when !== null && isLngLat(x.position) ? { kind, at: when, names: (isObject(x.names) ? x.names : {}) as Names, position: x.position, value: typeof x.value === 'number' ? x.value : null } : null;
    return [{ id: text(e.id), seq: Number(e.seq) || 0, at, by: text(e.by), action, text: text(e.text), drill: e.drill === true, drillName: text(e.drill_name), event }];
  });
}
export function readDrills(v: unknown): Drill[] {
  return list(v).flatMap((d): Drill[] => {
    const [kind, started] = [kindOf(d.kind), timeOf(d.started)];
    if (!kind || started === null || !isLngLat(d.position)) return [];
    return [{ id: text(d.id), name: text(d.name), kind, level: LEVELS.find((l) => l === d.severity) ?? 'critical', position: d.position, km: Number(d.radius_km) || 10, note: text(d.note), started, by: text(d.by), ended: timeOf(d.ended) }];
  });
}
export const getJournal = (limit: number, signal?: AbortSignal) => api<unknown>(`/journal?limit=${limit}`, { signal }).then(readEntries);
/** What is written of a drill carries its mark for ever. */
export const writeDown = (said: string, drill?: string) => api('/journal', { method: 'POST', body: { text: said, ...(drill && { drill_id: drill }) } });

/** The running ones: all who are signed in see them on the map. */
export const drills = createStore<{ list: readonly Drill[] }>({ list: [] });
export const useDrills = () => useStore(drills, (s) => s.list);
export async function loadDrills(signal?: AbortSignal): Promise<readonly Drill[]> {
  const all = readDrills(await api<unknown>('/drills', { signal })).filter((d) => d.ended === null);
  // The same list must not draw the map again.
  if (JSON.stringify(all) !== JSON.stringify(drills.get().list)) drills.set({ list: all });
  return all;
}
export async function startDrill(d: Pick<Drill, 'name' | 'kind' | 'position' | 'km'>): Promise<Drill | null> {
  const made = readDrills([await api<unknown>('/drills', { method: 'POST', body: { name: d.name, kind: d.kind, position: d.position, radius_km: d.km } })])[0] ?? null;
  await loadDrills().catch(() => {});
  return made;
}
export async function endDrill(id: string) {
  await api(`/drills/${id}/end`, { method: 'POST' });
  await loadDrills();
}
