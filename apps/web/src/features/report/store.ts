import { createStore, useStore } from '../../lib/store';

interface State {
  step: 'shots' | 'data' | 'ready' | 'failed' | null;
  url: string | null;
  file: string;
}
/** The report that is being made or was made last. */
export const report = createStore<State>({ step: null, url: null, file: '' });
export const useReport = <R>(select: (s: State) => R) => useStore(report, select);
/** The file is large: it is let go when nobody can press for it any more. */
export function dropReport() {
  const { url } = report.get();
  if (url) URL.revokeObjectURL(url);
  report.set({ step: null, url: null, file: '' });
}
