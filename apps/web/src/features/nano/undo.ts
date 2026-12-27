import { createStore, useStore } from '../../lib/store';

/** One thing that was done and can be taken back. */
export interface Step {
  /** What it was, in the language of the user: "The place “Home” was saved". */
  what: string;
  /** Puts back what this step has changed, and nothing else. A rejection is told to the user. */
  undo(): void | Promise<void>;
  /** Of the camera and the layers alone: it means nothing any more when the map has been given back. */
  map?: true;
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

/** Only show.ts: a request begins; what comes back ends it, with a step that goes before all others of it when there is one. */
export function during(what: string): (first?: Step | null) => void {
  const mine: Group = { what, steps: [] };
  current = mine;
  return (first) => {
    if (current !== mine) return;
    if (first) {
      mine.steps.unshift(first);
      if (!undone.get().list.includes(mine)) push(mine);
    }
    current = null;
  };
}
/** The map has again what it had before Nano: to put back a camera of a show would be a surprise. */
export function dropMapSteps() {
  const list = undone.get().list.map((g) => ({ ...g, steps: g.steps.filter((s) => !s.map) })).filter((g) => g.steps.length);
  undone.set({ list });
}
/** Takes back the last one; its name, or `null` when there is nothing left. */
export async function undoLast(): Promise<string | null> {
  const { list } = undone.get();
  const last = list.at(-1);
  // The request that takes back is not a step itself.
  current = null;
  if (!last) return null;
  undone.set({ list: list.slice(0, -1) });
  for (const s of [...last.steps].reverse()) await s.undo();
  return last.what;
}
export const forgetSteps = () => ((current = null), undone.set({ list: [] }));
export const useUndo = () => useStore(undone, (s) => s.list.at(-1) ?? null);
