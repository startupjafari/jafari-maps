import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError, isAbort } from '../../../lib/api';

export interface Live<T> {
  data: T | undefined;
  /** The last request failed; `data` is what was known before. */
  error: ApiError | null;
  reload(): Promise<void>;
}

/** Keeps the last answer on the screen and, while `every` is set and the page is in sight, asks again and again.
 *  The next request starts only after the previous one has ended. */
export function useLive<T>(load: (signal: AbortSignal) => Promise<T>, every: (data: T | undefined) => number | null = () => null): Live<T> {
  const [state, setState] = useState<{ data: T | undefined; error: ApiError | null }>({ data: undefined, error: null });
  const fn = useRef({ load, every });
  fn.current = { load, every };
  const ctl = useRef<AbortController | null>(null);
  const reload = useCallback(async () => {
    ctl.current?.abort();
    const mine = (ctl.current = new AbortController());
    try {
      const data = await fn.current.load(mine.signal);
      if (!mine.signal.aborted) setState({ data, error: null });
    } catch (e) {
      if (mine.signal.aborted || isAbort(e)) return;
      setState((s) => ({ data: s.data, error: e instanceof ApiError ? e : new ApiError('client', 0, String(e)) }));
    }
  }, []);
  useEffect(() => {
    void reload();
    return () => ctl.current?.abort();
  }, [reload]);
  useEffect(() => {
    // A new state object comes with every answer, so this rearms itself.
    const ms = state.error ? 5000 : fn.current.every(state.data);
    if (ms === null || (state.error && state.data === undefined)) return;
    const ask = () => {
      if (document.hidden) addEventListener('visibilitychange', ask, { once: true });
      else void reload();
    };
    const timer = setTimeout(ask, ms);
    return () => {
      clearTimeout(timer);
      removeEventListener('visibilitychange', ask);
    };
  }, [state, reload]);
  return { ...state, reload };
}
