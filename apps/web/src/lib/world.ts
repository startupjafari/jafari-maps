import type { Bounds, Camera, DatasetInfo, Language, LngLat } from '@jafari/maps';
import { countryName } from '../i18n/countries';
import { api, isAbort } from './api';
import { createStore, type Store, useStore as use } from './store';

/** `GET /api/v1/world`: the countries under the one map, docs/WORLD.md. */
export interface WorldMember extends DatasetInfo {
  created: string;
  /** Of its files on the disk of the server. */
  bytes: number;
  countries: string[] | null;
  sources: { id: string; version: string; license: string; attribution: string; url: string }[];
}
type Names = Partial<Record<Language, string>>;
export interface WorldInfo {
  version: string;
  base: WorldMember;
  members: WorldMember[];
  /** Datasets that are maps of their own only. */
  apart: string[];
  /** Known to the server but not installed. */
  missing: { id: string; names: Names }[];
}

/** Whose data are in the middle of the map. */
export interface Region {
  /** `null`: only the overview is here. */
  dataset: string | null;
  names: Names | null;
  /** The country by the overview; `null` at sea. */
  country: Names | null;
  routing: boolean;
}

export const world = createStore<{ info: WorldInfo | null; region: Region | null }>({ info: null, region: null });
export const useWorld = () => use(world, (s) => s.info);
export const useRegion = () => use(world, (s) => s.region);

export const isWorld = (d: DatasetInfo | null | undefined): boolean => !!d?.composite;
export const nameIn = (names: Names | null | undefined, lang: Language, id = '') => names?.[lang] ?? names?.en ?? id;

/** Countries and territories on the maps: a large country comes in parts, and one map may hold several of them. */
export function landsOf(members: readonly Pick<WorldMember, 'id' | 'countries'>[]): number {
  // A map that does not name its land is still a map of some.
  return new Set(members.flatMap((m) => (m.countries?.length ? m.countries : [m.id]))).size;
}

export const getWorld = (signal?: AbortSignal) => api<WorldInfo>('/world', { signal });
export const getRegion = ([lon, lat]: LngLat, signal: AbortSignal) => api<Region>(`/world/at?lat=${lat.toFixed(4)}&lon=${lon.toFixed(4)}`, { signal });

/** Where to open the map when the address does not say: one country is shown whole, several as the world. */
export const homeOf = (info: WorldInfo): Bounds => (info.members.length === 1 ? frameOf(info.members[0]!) : info.base.bbox);

/** What to show of a dataset: a country at the 180th meridian has a `bbox` round the whole world. */
export const frameOf = (d: Pick<DatasetInfo, 'bbox' | 'frame'>): Bounds => d.frame ?? d.bbox;

/** The dataset of an object of the world, else the one that is open. */
export function ownerOf(dataset: DatasetInfo | null, id: string | undefined): DatasetInfo | null {
  if (!isWorld(dataset)) return dataset;
  const { info } = world.get();
  return info?.members.find((m) => m.id === id) ?? (info?.base.id === id ? info!.base : dataset);
}

/** Whose land it is, ISO 3166-1; `null`: the sea, or a map of several countries that does not tell. */
export async function countryAt(at: LngLat, signal: AbortSignal): Promise<string | null> {
  return landIn(await getRegion(at, signal), world.get().info);
}
function landIn(region: Region, info: WorldInfo | null): string | null {
  const lands = info?.members.find((m) => m.id === region.dataset)?.countries ?? [];
  if (lands.length < 2) return lands[0] ?? null;
  return lands.find((c) => countryName(c, 'en') === region.country?.en) ?? null;
}

const PAUSE = 350;
/** Farther out several countries are in view, and the overview is what is wanted. */
export const NEAR_ZOOM = 8;
/** From here on one country may fill the view. */
export const FAR_ZOOM = 3.6;

/** The country with detailed statistics of its own. */
export const HOME = 'KZ';
export const homeOfStats = (info: WorldInfo | null) => info?.members.find((m) => m.countries?.includes(HOME));

/** The country the map looks at, ISO 3166-1; `''`: all of them, or one that is not installed; `null`: at the sea, or not known yet. */
export function looksAt(zoom: number, region: Region | null, info: WorldInfo | null): string | null {
  if (zoom < FAR_ZOOM) return '';
  if (!region || (!region.dataset && !region.country)) return null;
  return landIn(region, info) ?? '';
}
/** Follows the middle of the map. Returns the way to stop. */
export function followRegion(camera: Pick<Store<Camera>, 'get' | 'subscribe'>): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let request: AbortController | null = null;
  let asked = '';
  const look = () => {
    const { center, zoom } = camera.get();
    const key = zoom < FAR_ZOOM ? 'far' : center.map((v) => v.toFixed(2)).join();
    if (key === asked) return;
    clearTimeout(timer);
    timer = setTimeout(() => {
      asked = key;
      request?.abort();
      if (key === 'far') return world.set({ region: null });
      const ctl = (request = new AbortController());
      getRegion(center, ctl.signal).then(
        (region) => !ctl.signal.aborted && world.set({ region }),
        (e: unknown) => {
          // Without an answer nothing is claimed about the place.
          if (!isAbort(e) && !ctl.signal.aborted) (asked = ''), world.set({ region: null });
        },
      );
    }, PAUSE);
  };
  look();
  const off = camera.subscribe(look);
  return () => {
    off();
    clearTimeout(timer);
    request?.abort();
    world.set({ region: null });
  };
}
