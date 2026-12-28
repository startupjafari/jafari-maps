import type { LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { api } from '../../lib/api';
import { explain } from '../../lib/errors';
import { newId } from '../../lib/id';
import { nav } from '../../lib/nav';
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
  /** The body it is on; `null` is the Earth. */
  body: string | null;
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

/** The server keeps the name of a colour as it is given and leaves its meaning to us: `moon-blue` is blue and on the Moon.
 *  So a place of another body is told from those of the Earth by every client that knows of bodies, and by the file of the browser. */
const written = ({ body, color, ...rest }: Omit<Place, 'id'> & { id?: string }) => ({ ...rest, color: body ? `${body}-${color}` : color });
const clean = (v: unknown): Place | null => {
  if (!isObject(v) || typeof v.id !== 'string' || typeof v.name !== 'string' || !isLngLat(v.position)) return null;
  const [, body = null, color] = /^(?:([a-z][a-z0-9-]*)-)?([a-z]+)$/.exec(String(v.color)) ?? [];
  return { id: v.id, name: v.name, note: typeof v.note === 'string' ? v.note : '', position: v.position, color: colorKey(color), body };
};
const cleanAll = (v: unknown) => (Array.isArray(v) ? v.map(clean).filter((p) => p !== null) : []);

interface State {
  /** Kept on the server; otherwise in this browser. */
  remote: boolean;
  /** Of the body on the screen. */
  items: Place[] | null;
  /** Of all bodies. */
  all: Place[] | null;
  error: unknown;
  /** Places left in the browser after signing in. */
  leftover: Place[];
}
const readLocal = () => cleanAll(load('places', Array.isArray, []));
export const places = createStore<State>({ remote: false, items: null, all: null, error: null, leftover: [] });
export const usePlaces = <R>(select: (s: State) => R) => useStore(places, select);

const here = (all: Place[] | null) => all?.filter((p) => p.body === nav.get().body) ?? null;
const put = (all: Place[] | null) => ({ all, items: here(all) });
let shown = nav.get().body;
nav.subscribe(() => {
  const { body } = nav.get();
  if (body === shown) return;
  shown = body;
  places.set({ items: here(places.get().all) });
});

export async function loadPlaces() {
  const { user, status } = session.get();
  if (status === 'loading') return;
  if (!user) return places.set({ remote: false, ...put(readLocal()), error: null, leftover: [] });
  places.set({ remote: true, ...put(null), error: null, leftover: readLocal() });
  try {
    const all = cleanAll(await api<unknown>('/places'));
    if (session.get().user?.id === user.id) places.set(put(all));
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

function commitLocal(all: Place[]) {
  if (!save('places', all.map(written))) toast(t().places.saveFailed, { tone: 'error' });
  places.set(put(all));
}

/** Without a body it is of the one on the screen. */
type Draft = Omit<Place, 'id' | 'body'> & { body?: string | null };

export async function addPlace(draft: Draft): Promise<void> {
  const { remote, all } = places.get();
  const d = { ...draft, body: draft.body === undefined ? nav.get().body : draft.body };
  if (!remote) return commitLocal([{ ...d, id: newId() }, ...(all ?? [])]);
  const made = clean(await api<unknown>('/places', { method: 'POST', body: written(d) }));
  if (made) places.set(put([made, ...(places.get().all ?? [])]));
}

export async function updatePlace(id: string, draft: Draft): Promise<void> {
  const body = draft.body === undefined ? (places.get().all?.find((p) => p.id === id)?.body ?? null) : draft.body;
  const d = { ...draft, body };
  if (places.get().remote) await api(`/places/${id}`, { method: 'PATCH', body: written(d) });
  const all = (places.get().all ?? []).map((p) => (p.id === id ? { ...d, id } : p));
  if (places.get().remote) places.set(put(all));
  else commitLocal(all);
}

/** Without a word: for who tells of it in their own way. */
export async function removePlaceQuietly(p: Pick<Place, 'id'>): Promise<void> {
  if (places.get().remote) await api(`/places/${p.id}`, { method: 'DELETE' });
  const all = (places.get().all ?? []).filter((x) => x.id !== p.id);
  if (places.get().remote) places.set(put(all));
  else commitLocal(all);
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
    save('places', left.length ? left.map(written) : null);
    places.set({ leftover: left });
  }
  toast(t().places.moved);
}

/** The favourite at this spot, if there is one (about a metre of tolerance). */
export const placeAt = (items: Place[] | null, p: LngLat) =>
  items?.find((x) => Math.abs(x.position[0] - p[0]) < 1e-5 && Math.abs(x.position[1] - p[1]) < 1e-5);
