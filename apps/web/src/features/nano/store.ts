import type { LngLat } from '@jafari/maps';
import type { Happening } from '../command/model';
import type { NanoDict } from '../../i18n/nano';
import { createStore, useStore } from '../../lib/store';
import type { Answer } from './turns';
import type { Fact, Place } from './facts';
import type { Ask } from './saved';

/** One place of the show, with what is said there. */
export interface Stop {
  key: string;
  title: string;
  sub: string;
  facts: Fact[];
  /** Said and written under the title: numbers of the data in ready sentences. */
  say?: string;
  /** Whose data these are. */
  note?: string;
  /** Said to "why this answer?", when the place knows it itself. */
  how?: Answer['how'];
  /** What a report is made of; the world has none. */
  place: Place | null;
}
export type Phase = 'idle' | 'thinking' | 'looking' | 'show' | 'done';
export type Problem = keyof Pick<NanoDict, 'notUnderstood' | 'noLayer' | 'noRoute'> | { missing: string } | { say: string };

export interface State {
  open: boolean;
  phase: Phase;
  text: string;
  stops: readonly Stop[];
  index: number;
  /** What was understood, before it is found: names and the topic. */
  got: readonly string[];
  /** The device is slow: nothing moves without need. */
  calm: boolean;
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
  /** What was shown, to be kept or passed on; `null`: nothing that could be said again. */
  ask: Ask | null;
  /** Stands in the line and waits for the user. */
  draft: string;
  /** The second thing that was asked for in the same words. */
  next: string | null;
  /** Three or four orders of one request, and how far they are. */
  steps: Steps | null;
}
export interface Steps {
  list: readonly string[];
  at: number;
  /** Which of them could not be carried out. */
  bad: readonly number[];
  /** The person has stopped before the next one. */
  held?: boolean;
}
export const START: State = { open: false, phase: 'idle', text: '', got: [], calm: false, stops: [], index: 0, there: false, paused: false, versus: false, problem: null, ms: null, down: false, events: [], answer: null, ask: null, draft: '', next: null, steps: null };
export const nano = createStore<State>(START);
/** What was spoken of last on the map of another body: "and how deep is it?" is about it. */
export interface Spot {
  name: string;
  at: LngLat;
  /** Metres across; `null`: not known. */
  size: number | null;
  /** Its card, when it is one of the objects of the map. */
  id: string | null;
  class: string;
}
export const onBody: { spot: Spot | null } = { spot: null };
/** What was on the screen when the present request was said: "why this answer?" and "undo" are about it. */
export const prior: { state: State } = { state: START };
export const useNano = <R>(select: (s: State) => R) => useStore(nano, select);
