import { createStore, useStore } from '../../lib/store';

export type Format = 'wide' | 'tall';
interface State {
  /** `choose`: which one it is to be. */
  step: 'choose' | 'preparing' | 'making' | 'finishing' | 'ready' | 'failed' | 'unsupported' | null;
  /** From 0 to 1. */
  part: number;
  file: File | null;
  url: string | null;
  ms: number;
  /** What the browser could not do. */
  note: 'mute' | 'noVoice' | 'live' | null;
}
const NONE: State = { step: null, part: 0, file: null, url: null, ms: 0, note: null };
/** The video that is being made or was made last. */
export const film = createStore<State>(NONE);
export const useFilm = <R>(select: (s: State) => R) => useStore(film, select);

let making: AbortController | null = null;
export const isFilming = () => making !== null;
/** Ends a recording, and lets a file go that nobody can press for any more. */
export function dropFilm() {
  making?.abort();
  making = null;
  const { url } = film.get();
  if (url) URL.revokeObjectURL(url);
  film.set(NONE);
}
export async function startFilm(format: Format, voiced: boolean) {
  dropFilm();
  const mine = new AbortController();
  making = mine;
  film.set({ step: 'preparing' });
  try {
    const { record } = await import('./film');
    const made = await record(format, voiced, mine.signal);
    if (!mine.signal.aborted) film.set({ step: 'ready', part: 1, file: made.file, url: URL.createObjectURL(made.file), ms: made.ms, note: made.note });
  } catch (e) {
    if (mine.signal.aborted) return;
    const cannot = e instanceof DOMException && e.name === 'NotSupportedError';
    if (!cannot) console.error(e);
    film.set({ ...NONE, step: cannot ? 'unsupported' : 'failed' });
  } finally {
    if (making === mine) making = null;
  }
}
