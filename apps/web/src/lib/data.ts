import type { DatasetInfo, LngLat } from '@jafari/maps';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError, getDatasets, getElevations, isAbort, type Profile } from './api';
import { createStore, useStore } from './store';

export interface Loaded<T> {
  data: T | undefined;
  error: ApiError | null;
  loading: boolean;
  reload(): void;
}

/** Runs `load` whenever `key` changes; the previous request is aborted, so a
 *  slow old answer can never replace a new one. `key === null` means idle. */
export function useLoad<T>(key: string | null, load: (signal: AbortSignal) => Promise<T>, o: { keep?: boolean; delay?: number } = {}): Loaded<T> {
  const [state, setState] = useState<{ key: string | null; data?: T; error: ApiError | null }>({ key: null, error: null });
  const [round, setRound] = useState(0);
  const fn = useRef(load);
  fn.current = load;
  const { delay = 0, keep = false } = o;
  useEffect(() => {
    if (key === null) return;
    const ctl = new AbortController();
    const timer = setTimeout(() => {
      fn.current(ctl.signal).then(
        (data) => !ctl.signal.aborted && setState({ key, data, error: null }),
        (e: unknown) => {
          if (ctl.signal.aborted || isAbort(e)) return;
          setState({ key, error: e instanceof ApiError ? e : new ApiError('client', 0, String(e)) });
        },
      );
    }, delay);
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
  return { data: key !== null && (fresh || keep) ? state.data : undefined, error: fresh ? state.error : null, loading: key !== null && !fresh, reload };
}

export const CAPABILITIES = ['tiles', 'search', 'routing', 'terrain'] as const;
export type Capability = (typeof CAPABILITIES)[number];

interface DatasetsState {
  list: DatasetInfo[] | null;
  current: DatasetInfo | null;
  error: ApiError | null;
}
export const datasets = createStore<DatasetsState>({ list: null, current: null, error: null });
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

export async function loadDatasets(wanted: string | null) {
  datasets.set({ error: null });
  try {
    const list = await getDatasets();
    const usable = list.filter((d) => can(d, 'tiles'));
    datasets.set({ list, current: usable.find((d) => d.id === wanted) ?? usable[0] ?? list[0] ?? null });
  } catch (e) {
    datasets.set({ error: e instanceof ApiError ? e : new ApiError('client', 0, String(e)) });
  }
}
