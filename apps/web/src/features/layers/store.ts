import { toast } from '@jafari/maps-ui';
import { t } from '../../i18n';
import { ApiError, isAbort } from '../../lib/api';
import { type Catalog, type CatalogLayer, getCatalog, isBase, isPicture } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { type LayerChoice, type LayerChoices, MAX_LAYERS, nav, refine } from '../../lib/nav';
import { session } from '../../lib/session';
import { catalogTry, PAUSES } from '../../lib/retry';
import { isObject, load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';

interface State {
  catalog: Catalog | null;
  /** The last request failed; `catalog` is what was known before. */
  error: ApiError | null;
}
export const catalogStore = createStore<State>({ catalog: null, error: null });
export const useCatalog = <R>(select: (s: State) => R) => useStore(catalogStore, select);

const MINUTE = 60_000;
let ctl: AbortController | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
/** When the next request is due. */
let due = 0;
let users = 0;
/** Answers in a row without a whole catalogue. */
let tries = 0;

/** Cheap: numbers, times and versions only. Objects are asked for again only where a version has changed. */
export async function refreshCatalog() {
  const dataset = datasets.get().current;
  if (!dataset) return;
  ctl?.abort();
  clearTimeout(timer);
  const mine = (ctl = new AbortController());
  let next = MINUTE;
  due = Date.now() + next;
  try {
    const catalog = await getCatalog(dataset.id, mine.signal);
    if (mine.signal.aborted) return;
    catalogStore.set({ catalog, error: null });
    // After the last of the pauses the usual minute is enough.
    if (catalog.preparing) next = (PAUSES[tries++] ?? 60) * 1000;
    else tries = 0;
  } catch (e) {
    if (mine.signal.aborted || isAbort(e)) return;
    const error = e instanceof ApiError ? e : new ApiError('client', 0, String(e));
    catalogStore.set({ error });
    next = catalogTry(error, tries++, catalogStore.get().catalog !== null);
  }
  due = Date.now() + next;
  if (users && !document.hidden) timer = setTimeout(() => void refreshCatalog(), next);
}

const wake = () => {
  clearTimeout(timer);
  if (document.hidden) return;
  // The network is back: the pause was for a server out of reach. A busy one is left alone as long as it asked.
  if (catalogStore.get().error?.code === 'offline') void refreshCatalog();
  else timer = setTimeout(() => void refreshCatalog(), Math.max(0, due - Date.now()));
};

/** Keeps the catalogue fresh while somebody needs it and the page is seen. */
export function followCatalog(): () => void {
  users += 1;
  if (users === 1) {
    document.addEventListener('visibilitychange', wake);
    addEventListener('online', wake);
    if (!document.hidden) void refreshCatalog();
  }
  return () => {
    users -= 1;
    if (users) return;
    document.removeEventListener('visibilitychange', wake);
    removeEventListener('online', wake);
    clearTimeout(timer);
  };
}

// Another dataset or another person: other layers.
let about = '';
const changed = () => {
  const now = `${datasets.get().current?.id} ${datasets.get().current?.version} ${session.get().user?.id}`;
  if (now === about) return;
  about = now;
  tries = 0;
  ctl?.abort();
  catalogStore.set({ catalog: null, error: null });
  if (users) void refreshCatalog();
};
datasets.subscribe(changed);
session.subscribe(changed);

// ------------------------------------------------------------------ choices --

/** Parts of the map are shown until they are hidden, everything else is off until it is asked for. */
export const isOn = (l: Pick<CatalogLayer, 'id' | 'origin' | 'geometry' | 'raster' | 'theme'>, choices: LayerChoices) => {
  if (isPicture(l)) return false;
  const c = choices[l.id];
  return isBase(l) ? c !== false : c !== undefined && c !== false;
};

const without = (choices: LayerChoices, id: string): Record<string, LayerChoice> => {
  const { [id]: _, ...rest } = choices;
  return rest;
};
/** Layers beyond the map itself: only they are limited. */
export const countOn = (list: readonly CatalogLayer[], choices: LayerChoices) => list.filter((l) => !isBase(l) && isOn(l, choices)).length;

export function choose(l: CatalogLayer, choice: LayerChoice) {
  if (l.closed) return;
  const { layers } = nav.get();
  const base = isBase(l);
  if (choice !== false && !base && !isOn(l, layers) && countOn(catalogStore.get().catalog?.layers ?? [], layers) >= MAX_LAYERS) {
    toast(t().catalog.limit(MAX_LAYERS), { tone: 'error' });
    return;
  }
  refine({ layers: withChoice(layers, l, choice) });
}
/** The choices with one of them changed. */
export function withChoice(layers: LayerChoices, l: CatalogLayer, choice: LayerChoice): LayerChoices {
  let rest = without(layers, l.id);
  // Two maps of values in one place could not be told apart.
  if (l.statistics && choice !== false) for (const o of catalogStore.get().catalog?.layers ?? []) if (o.statistics) rest = without(rest, o.id);
  // Only what differs from the usual is written into the address.
  return choice === isBase(l) ? rest : { ...rest, [l.id]: choice };
}

/** One subcategory on or off. All of them is the whole layer; none of them is the layer turned off. */
export function toggleKind(l: CatalogLayer, id: string) {
  const all = l.categories.map((c) => c.id);
  const now = nav.get().layers[l.id];
  const chosen = new Set(typeof now === 'object' ? now : all);
  if (!chosen.delete(id)) chosen.add(id);
  const list = all.filter((x) => chosen.has(x));
  choose(l, list.length === all.length ? true : list.length ? list : false);
}

/** One of a family on the map, or none of it. */
export function showOnly(family: readonly CatalogLayer[], l: CatalogLayer | null) {
  const { layers } = nav.get();
  refine({ layers: Object.fromEntries(Object.entries(layers).filter(([id]) => id === l?.id || !family.some((x) => x.id === id))) });
  if (l) choose(l, true);
}

export const allOff = () => refine({ layers: {} });

// ------------------------------------------------------------ look and filter --

const isShares = (v: unknown): v is Record<string, number> => isObject(v) && Object.values(v).every((x) => typeof x === 'number' && x >= 0.1 && x <= 1);
const looks = createStore<{ opacity: Readonly<Record<string, number>> }>({ opacity: load('layerOpacity', isShares, {}) });
export const useOpacities = () => useStore(looks, (s) => s.opacity);
/** Colours over the map let it through, a point covers little of it, and a pale picture of the Earth would be of another colour. */
export const opacityOf = (l: CatalogLayer, all: Readonly<Record<string, number>>) => all[l.id] ?? (l.geometry === 'raster' && l.theme !== 'satellite' ? 0.7 : l.statistics ? 0.8 : 1);
export function setOpacity(id: string, v: number) {
  const opacity = { ...looks.get().opacity, [id]: v };
  looks.set({ opacity });
  save('layerOpacity', opacity);
}

/** What is typed into "Find in this layer". Not in the address: it is a look, not a state of the map. */
const filters = createStore<{ q: Readonly<Record<string, string>> }>({ q: {} });
export const useFilters = () => useStore(filters, (s) => s.q);
export const setFilter = (id: string, q: string) => filters.set({ q: { ...filters.get().q, [id]: q } });
