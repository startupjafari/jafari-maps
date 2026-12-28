import type { LngLat } from '@jafari/maps';
import { useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { type CommandDict, commandDict } from '../../i18n/command';
import { ApiError, isAbort } from '../../lib/api';
import { isObject, load, save } from '../../lib/storage';
import { openCentre } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import type { Area, Happening, Kind, Level, Summary } from './model';
import { KINDS, LEVELS } from './model';

export const useWords = (): CommandDict => commandDict[useLang()];

export type Tab = 'feed' | 'alerts' | 'rules' | 'sources' | 'devices' | 'journal';
export const PERIODS = { day: 86_400_000, week: 7 * 86_400_000, month: 30 * 86_400_000 } as const;
export type Period = keyof typeof PERIODS;
export interface Filter {
  period: Period;
  where: 'all' | 'view';
  level: Level;
  /** Empty: all. */
  kinds: readonly Kind[];
}
export const FILTER: Filter = { period: 'day', where: 'all', level: 'info', kinds: [] };
const isFilter = (v: unknown): v is Filter =>
  isObject(v) && typeof v.period === 'string' && Object.hasOwn(PERIODS, v.period) && (v.where === 'all' || v.where === 'view') && LEVELS.some((l) => l === v.level) && Array.isArray(v.kinds) && v.kinds.every((k) => KINDS.some((x) => x === k));

/** A rule while it is being written. */
export interface Draft {
  id: string | null;
  name: string;
  kinds: readonly Kind[];
  severity: Level;
  mode: 'all' | 'polygon' | 'layer';
  polygon: LngLat[];
  layer: string;
  radius: string;
}
export const draftOf = (area: Area | null): Pick<Draft, 'mode' | 'polygon' | 'layer' | 'radius'> => ({
  mode: !area ? 'all' : 'polygon' in area ? 'polygon' : 'layer',
  polygon: area && 'polygon' in area ? area.polygon : [],
  layer: area && 'layer' in area ? area.layer : '',
  radius: area && 'layer' in area ? String(area.radius_km) : '20',
});

interface State {
  filter: Filter;
  tab: Tab;
  /** The event whose details are open. Kept as it was: it may leave the feed while it is read. */
  event: Happening | null;
  /** The device whose track is open. */
  device: string | null;
  draft: Draft | null;
  /** Something the user has pointed at in a list. */
  spot: { position: LngLat; name: string } | null;
}
/** Outlives the panel: "back" from a card returns to the same place. */
export const command = createStore<State>({ filter: load('commandFilter', isFilter, FILTER), tab: 'feed', event: null, device: null, draft: null, spot: null });
export const useCommand = <R>(select: (s: State) => R) => useStore(command, select);
export function setFilter(patch: Partial<Filter>) {
  const filter = { ...command.get().filter, ...patch };
  save('commandFilter', filter);
  command.set({ filter });
}
export const openEvent = (event: Happening | null) => command.set({ event, spot: null, ...(event && { tab: 'feed' as const }) });
/** The event with its details, wherever it was pressed. */
export const showEvent = (event: Happening) => {
  openEvent(event);
  openCentre();
};
export const openTab = (tab: Tab) => command.set({ tab, spot: null });

/** What the plate on the map says; `null` while the mode is off. */
export interface Live {
  summary: Poll<Summary>;
  open: number;
  news: readonly Happening[];
  seen(): void;
}
export const live = createStore<{ now: Live | null }>({ now: null });

// -------------------------------------------------------------- the clock --

/** Ages are counted from the clock of the server: that of the browser may be wrong. */
let skew = 0;
export const tellTime = (now: number) => void (skew = now - Date.now());
export const serverNow = () => Date.now() + skew;
/** Renders again as ages grow. */
export function useServerNow(): number {
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => tick((n) => n + 1), 10_000);
    return () => clearInterval(timer);
  }, []);
  return serverNow();
}

// ---------------------------------------------------------------- polling --

export const EVERY = 15_000;
export interface Poll<T> {
  data: T | undefined;
  /** The last request failed; `data` is what was known before. */
  error: ApiError | null;
  /** When `data` came, by the clock of the server. */
  at: number;
  /** `data` answers another question than the one asked now. */
  old: boolean;
  reload(): void;
}

/** Asks at once and then every 15 seconds while the page is in sight; `null`: does not ask. The next request starts after the last one has ended. */
export function usePoll<T>(key: string | null, ask: (signal: AbortSignal) => Promise<T>): Poll<T> {
  const [state, setState] = useState<{ key: string | null; data: T | undefined; error: ApiError | null; at: number }>({ key: null, data: undefined, error: null, at: 0 });
  const [round, setRound] = useState(0);
  const fn = useRef(ask);
  fn.current = ask;
  useEffect(() => {
    if (key === null) return;
    const ctl = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let [due, busy] = [0, false];
    const run = async () => {
      if (busy || document.hidden) return;
      busy = true;
      let pause = EVERY;
      try {
        const data = await fn.current(ctl.signal);
        if (ctl.signal.aborted) return;
        setState({ key, data, error: null, at: serverNow() });
      } catch (e) {
        if (ctl.signal.aborted || isAbort(e)) return;
        const error = e instanceof ApiError ? e : new ApiError('client', 0, String(e));
        pause = Math.max(pause, (error.retryAfter ?? 0) * 1000);
        setState((s) => ({ ...s, key, error }));
      }
      busy = false;
      due = Date.now() + pause;
      timer = setTimeout(() => void run(), pause);
    };
    const seen = () => {
      clearTimeout(timer);
      if (!document.hidden && !busy) timer = setTimeout(() => void run(), Math.max(0, due - Date.now()));
    };
    void run();
    document.addEventListener('visibilitychange', seen);
    addEventListener('online', seen);
    return () => {
      ctl.abort();
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', seen);
      removeEventListener('online', seen);
    };
  }, [key, round]);
  const mine = key !== null;
  return { data: mine ? state.data : undefined, error: mine && state.key === key ? state.error : null, at: state.at, old: state.key !== key, reload: () => setRound((r) => r + 1) };
}
