import type { Happening } from '../command/model';
import type { NanoDict } from '../../i18n/nano';
import { createStore, useStore } from '../../lib/store';
import type { Answer } from './turns';
import type { Fact, Place } from './facts';

/** One place of the show, with what is said there. */
export interface Stop {
  key: string;
  title: string;
  sub: string;
  facts: Fact[];
  /** What a report is made of; the world has none. */
  place: Place | null;
}
export type Phase = 'idle' | 'thinking' | 'looking' | 'show' | 'done';
export type Problem = keyof Pick<NanoDict, 'notUnderstood' | 'noLayer' | 'noRoute'> | { missing: string } | { say: string };

interface State {
  open: boolean;
  phase: Phase;
  text: string;
  stops: readonly Stop[];
  index: number;
  /** The camera has arrived and the words may come. */
  there: boolean;
  paused: boolean;
  /** All stops are to be seen beside each other in the end. */
  versus: boolean;
  problem: Problem | null;
  /** How long Jafari Nano thought; `null`: this plan is not its own. */
  ms: number | null;
  /** It was asked and did not answer. */
  down: boolean;
  /** What to mark on the map while the show is on. */
  events: readonly Happening[];
  /** Said in words instead of the numbers of a stop. */
  answer: Answer | null;
  /** The second thing that was asked for in the same words. */
  next: string | null;
}
export const START: State = { open: false, phase: 'idle', text: '', stops: [], index: 0, there: false, paused: false, versus: false, problem: null, ms: null, down: false, events: [], answer: null, next: null };
export const nano = createStore<State>(START);
export const useNano = <R>(select: (s: State) => R) => useStore(nano, select);
