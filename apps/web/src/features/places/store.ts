import type { LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { api } from '../../lib/api';
import { explain } from '../../lib/errors';
import { newId } from '../../lib/id';
import { session } from '../../lib/session';
import { isLngLat, isObject, load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { t } from '../../i18n';

export interface Place {
  id: string;
  name: string;
  note: string;
  position: LngLat;
  color: ColorKey;
}

/** Fixed hex: these colours are also painted on the map and written to files. */
export const COLORS = [
  { key: 'blue', value: '#6ca8ff' },
  { key: 'green', value: '#35c99a' },
  { key: 'amber', value: '#f2b84b' },
  { key: 'red', value: '#ff6b6b' },
  { key: 'violet', value: '#b48eff' },
  { key: 'cyan', value: '#6cd0e6' },
] as const;
export type ColorKey = (typeof COLORS)[number]['key'];
export const colorOf = (key: ColorKey) => COLORS.find((c) => c.key === key)!.value;
const colorKey = (v: unknown): ColorKey => COLORS.find((c) => c.key === v)?.key ?? 'blue';

const clean = (v: unknown): Place | null =>
  isObject(v) && typeof v.id === 'string' && typeof v.name === 'string' && isLngLat(v.position)
    ? { id: v.id, name: v.name, note: typeof v.note === 'string' ? v.note : '', position: v.position, color: colorKey(v.color) }
    : null;
const cleanAll = (v: unknown) => (Array.isArray(v) ? v.map(clean).filter((p) => p !== null) : []);

interface State {
  /** Kept on the server; otherwise in this browser. */
  remote: boolean;
  items: Place[] | null;
  error: unknown;
  /** Places left in the browser after signing in. */
  leftover: Place[];
}
const readLocal = () => cleanAll(load('places', Array.isArray, []));
export const places = createStore<State>({ remote: false, items: null, error: null, leftover: [] });
export const usePlaces = <R>(select: (s: State) => R) => useStore(places, select);

export async function loadPlaces() {
  const { user, status } = session.get();
  if (status === 'loading') return;
  if (!user) return places.set({ remote: false, items: readLocal(), error: null, leftover: [] });
  places.set({ remote: true, items: null, error: null, leftover: readLocal() });
  try {
    const items = cleanAll(await api<unknown>('/places'));
    if (session.get().user?.id === user.id) places.set({ items });
  } catch (error) {
    if (session.get().user?.id === user.id) places.set({ error });
  }
}
let owner: string | null | undefined;
session.subscribe(() => {
  const { user, status } = session.get();
  if (status === 'loading' || owner === (user?.id ?? null)) return;
  owner = user?.id ?? null;
  void loadPlaces();
});

function commitLocal(items: Place[]) {
  if (!save('places', items)) toast(t().places.saveFailed, { tone: 'error' });
  places.set({ items });
}

type Draft = Omit<Place, 'id'>;

export async function addPlace(d: Draft): Promise<void> {
  const { remote, items } = places.get();
  if (!remote) return commitLocal([{ ...d, id: newId() }, ...(items ?? [])]);
  const made = clean(await api<unknown>('/places', { method: 'POST', body: d }));
  if (made) places.set({ items: [made, ...(places.get().items ?? [])] });
}

export async function updatePlace(id: string, d: Draft): Promise<void> {
  if (places.get().remote) await api(`/places/${id}`, { method: 'PATCH', body: d });
  const items = (places.get().items ?? []).map((p) => (p.id === id ? { ...d, id } : p));
  if (places.get().remote) places.set({ items });
  else commitLocal(items);
}

/** Without a word: for who tells of it in their own way. */
export async function removePlaceQuietly(p: Pick<Place, 'id'>): Promise<void> {
  if (places.get().remote) await api(`/places/${p.id}`, { method: 'DELETE' });
  const items = (places.get().items ?? []).filter((x) => x.id !== p.id);
  if (places.get().remote) places.set({ items });
  else commitLocal(items);
}
export async function removePlace(p: Place): Promise<void> {
  await removePlaceQuietly(p);
  const { id: _, ...draft } = p;
  toast(t().places.deleted(p.name), {
    action: { label: t().app.undo, run: () => void addPlace(draft).catch((e) => toast(explain(e).title, { tone: 'error' })) },
  });
}

/** Sends browser places to the account one by one; what fails stays here. */
export async function moveToAccount() {
  for (const p of places.get().leftover) {
    const { id, ...draft } = p;
    await addPlace(draft);
    const left = places.get().leftover.filter((x) => x.id !== id);
    save('places', left.length ? left : null);
    places.set({ leftover: left });
  }
  toast(t().places.moved);
}

/** The favourite at this spot, if there is one (about a metre of tolerance). */
export const placeAt = (items: Place[] | null, p: LngLat) =>
  items?.find((x) => Math.abs(x.position[0] - p[0]) < 1e-5 && Math.abs(x.position[1] - p[1]) < 1e-5);
