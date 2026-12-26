import { createStore, useStore } from '../../lib/store';

/** One thing that was done and can be taken back. */
export interface Step {
  /** What it was, in the language of the user: "The place “Home” was saved". */
  what: string;
  /** Puts back what this step has changed, and nothing else. A rejection is told to the user. */
  undo(): void | Promise<void>;
}
/** All that came of one request is taken back at once. */
interface Group {
  what: string;
  steps: Step[];
}
const MOST = 20;
export const undone = createStore<{ list: readonly Group[] }>({ list: [] });
/** The request that is being carried out: what is done meanwhile belongs to it. */
let current: Group | null = null;

/** Remembers how to take back what was just done. Within a request it joins the request, from a button it stands alone. */
export function did(step: Step) {
  if (current) {
    current.steps.push(step);
    if (!undone.get().list.includes(current)) push(current);
    return;
  }
  push({ what: step.what, steps: [step] });
}
const push = (g: Group) => undone.set({ list: [...undone.get().list, g].slice(-MOST) });

/** Only show.ts: a request begins; what comes back ends it. */
export function during(what: string): () => void {
  const mine: Group = { what, steps: [] };
  current = mine;
  return () => {
    if (current === mine) current = null;
  };
}
/** Takes back the last one; its name, or `null` when there is nothing left. */
export async function undoLast(): Promise<string | null> {
  const { list } = undone.get();
  const last = list.at(-1);
  if (!last) return null;
  undone.set({ list: list.slice(0, -1) });
  for (const s of last.steps.reverse()) await s.undo();
  return last.what;
}
export const forgetSteps = () => ((current = null), undone.set({ list: [] }));
export const useUndo = () => useStore(undone, (s) => s.list.at(-1) ?? null);
