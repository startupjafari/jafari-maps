import type { DatasetInfo, LngLat } from '@jafari/maps';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError, getDatasets, getElevations, isAbort, type Profile } from './api';
import type { Bounds } from '@jafari/maps';
import { isMoment, nextTry } from './retry';
import { createStore, useStore } from './store';
import { frameOf, getWorld, homeOf, isWorld, world, type WorldInfo } from './world';

export interface Loaded<T> {
  data: T | undefined;
  error: ApiError | null;
  loading: boolean;
  /** The server prepares its data and will be asked again without a press. */
  waiting: boolean;
  reload(): void;
}

/** Runs `load` whenever `key` changes; the previous request is aborted, so a
 *  slow old answer can never replace a new one. `key === null` means idle.
 *  While the server prepares its data the request is repeated, see `nextTry`. */
export function useLoad<T>(key: string | null, load: (signal: AbortSignal) => Promise<T>, o: { keep?: boolean; delay?: number } = {}): Loaded<T> {
  const [state, setState] = useState<{ key: string | null; data?: T; error: ApiError | null; waiting?: boolean }>({ key: null, error: null });
  const [round, setRound] = useState(0);
  const fn = useRef(load);
  fn.current = load;
  const { delay = 0, keep = false } = o;
  useEffect(() => {
    if (key === null) return;
    const ctl = new AbortController();
    let tries = 0;
    const run = () => {
      fn.current(ctl.signal).then(
        (data) => !ctl.signal.aborted && setState({ key, data, error: null }),
        (e: unknown) => {
          if (ctl.signal.aborted || isAbort(e)) return;
          const pause = nextTry(e, tries++);
          if (pause !== null) timer = setTimeout(run, pause);
          // It is still loading, only a little longer.
          if (pause !== null && isMoment(e)) return;
          setState({ key, error: e instanceof ApiError ? e : new ApiError('client', 0, String(e)), waiting: pause !== null });
        },
      );
    };
    let timer = setTimeout(run, delay);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  }, [key, round, delay]);
  const reload = useCallback(() => {
    setState((s) => ({ ...s, key: null, error: null }));
    setRound((r) => r + 1);
  }, []);
  const fresh = state.key === key && key !== null;
  return { data: key !== null && (fresh || keep) ? state.data : undefined, error: fresh ? state.error : null, loading: key !== null && !fresh, waiting: fresh && !!state.waiting, reload };
}

export const CAPABILITIES = ['tiles', 'search', 'routing', 'terrain'] as const;
export type Capability = (typeof CAPABILITIES)[number];

/** The body a dataset is of. The server names it, the SDK also knows its radius; without either it is the Earth. */
export function bodyOf(d: DatasetInfo): string {
  const { body } = d as { body?: string | { id: string } | null };
  return (typeof body === 'string' ? body : body?.id) || 'earth';
}

interface DatasetsState {
  /** Of the Earth. */
  list: DatasetInfo[] | null;
  /** Of other bodies, features/planet. */
  bodies: DatasetInfo[];
  current: DatasetInfo | null;
  /** What to show first when the address does not say. */
  home: Bounds | null;
  error: ApiError | null;
}
export const datasets = createStore<DatasetsState>({ list: null, bodies: [], current: null, home: null, error: null });
export const useDataset = () => useStore(datasets, (s) => s.current);
export const can = (d: DatasetInfo | null, c: Capability) => !!d?.capabilities?.includes(c);

/** Versions are named by the day of their data, `261221`; another name says nothing about time. */
export function datasetDate(version: string | undefined): number | null {
  const m = /^(\d{2})(\d{2})(\d{2})(?!\d)/.exec(version ?? '');
  if (!m) return null;
  const [y, month, day] = [2000 + Number(m[1]), Number(m[2]), Number(m[3])];
  const d = new Date(y, month - 1, day);
  return d.getMonth() === month - 1 && d.getDate() === day ? d.getTime() : null;
}

/** Travel modes of the road graph. An older server does not name them, and an older graph has these three. */
export const profilesOf = (d: DatasetInfo | null): readonly Profile[] => {
  const named = (d as { profiles?: unknown } | null)?.profiles;
  return Array.isArray(named) ? (['car', 'truck', 'foot', 'bicycle'] as const).filter((p) => named.includes(p)) : ['car', 'foot', 'bicycle'];
};

/** Metres above sea level by the terrain model. `null`: unknown, as is a failed request, since
 *  the height only adds to a card that is complete without it. */
export function useElevation(p: LngLat | null): { height: number | null; loading: boolean } {
  const d = useDataset();
  const { data, loading } = useLoad(d?.terrain && p ? `${d.id} ${d.version} ${p}` : null, (s) => getElevations([p!], d!.id, s));
  return { height: data?.[0] ?? null, loading };
}

let early: { list: Promise<DatasetInfo[]>; world: Promise<WorldInfo> } | null = null;
/** Asks for the maps before it is known who asks: whoever it is, the cookie is the same. Used by the first `loadDatasets` only. */
export function ahead() {
  early = { list: getDatasets(), world: getWorld() };
  // A refusal is asked for again.
  for (const p of Object.values(early)) p.catch(() => {});
}

export async function loadDatasets(wanted: string | null) {
  datasets.set({ error: null });
  const first = early;
  early = null;
  try {
    const all = await (first?.list.catch(() => getDatasets()) ?? getDatasets());
    const list = all.filter((d) => bodyOf(d) === 'earth');
    datasets.set({ bodies: all.filter((d) => bodyOf(d) !== 'earth') });
    const usable = list.filter((d) => can(d, 'tiles'));
    const named = usable.find((d) => d.id === wanted);
    const whole = usable.find(isWorld);
    if (whole) {
      // One map of the world, and an old link to a country only says where to look.
      const info = await (first?.world.catch(() => getWorld()) ?? getWorld());
      world.set({ info });
      if (!named || !info.apart.includes(named.id)) {
        const country = info.members.find((m) => m.id === wanted);
        datasets.set({ list, current: whole, home: country ? frameOf(country) : homeOf(info) });
        return;
      }
    }
    datasets.set({ list, current: named ?? usable[0] ?? list[0] ?? null, home: null });
  } catch (e) {
    datasets.set({ error: e instanceof ApiError ? e : new ApiError('client', 0, String(e)) });
  }
}
