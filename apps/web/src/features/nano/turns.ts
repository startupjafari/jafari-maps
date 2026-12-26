import type { JafariMap, Language } from '@jafari/maps';
import type { TalkDict } from '../../i18n/nano-talk';
import type { LucideIcon } from 'lucide-react';
import type { ComponentType } from 'react';
import type { Move } from './camera';
import type { Chosen } from './doubt';
import type { Place } from './facts';
import type { Light } from './light';
import type { Plan, Topic } from './plan';
import type { Stop } from './store';

/** What was shown last: "closer" and "and at night?" are about it. */
export interface Turn {
  text: string;
  plan: Plan;
  places: readonly Place[];
  /** What was said over the map. */
  stops: readonly Stop[];
  answer: Answer | null;
}

/** An answer in words. Numbers are always of the data of the map or of a file of the user, never of a model. */
export interface Answer {
  /** The main thing in one line. */
  title: string;
  /** One to three sentences; also what is read aloud. */
  text: string;
  /** A table, the best first; a press flies to the place, asks what is written in `ask`, or does `run`. */
  rows?: readonly { name: string; value: string; place?: Place; ask?: string; run?: () => void }[];
  /** Whose data these are and how old, or a warning that a model has written it. */
  note?: string;
  /** Written by a model, not taken from the data. */
  model?: boolean;
  /** Of a file of the user: never shown to a model. */
  own?: boolean;
  /** What else can be done with it, at the foot of the panel; the first is the main one. */
  actions?: readonly { label: string; icon: LucideIcon; run(): void }[];
  /** More than words and rows, between them and the note. Loaded with its answer. */
  view?: ComponentType;
}

export interface Doing {
  map: JafariMap;
  text: string;
  lang: Language;
  signal: AbortSignal;
  last: Turn | null;
  /** What was chosen for a name that several places have. */
  chosen?: Chosen;
  /** Flies over the places with their numbers and layers of the topic. Throws when the user has left. */
  tour(places: readonly Place[], topic: Topic | null, versus?: boolean): Promise<void>;
  /** Runs a plan as if the model had told it. `known`: places that need no search, beside their names in the plan. `light`: the time of day to see it at. */
  run(plan: Plan, known?: readonly (Place | undefined)[], light?: Light): Promise<void>;
  answer(a: Answer): void;
  /** Moves the camera and leaves everything that was said and shown. `far`: 1 is the usual step. */
  move(moves: readonly Move[], far: number): Promise<void>;
  /** The same place at another time of the day; `null`: as it is now. */
  light(light: Light | null): Promise<void>;
  /** The last show all over again. */
  again(): Promise<void>;
  /** To the next stop of the last show, to the one before, or on to its end. */
  go(to: 'next' | 'back' | 'on'): Promise<void>;
  /** A short word instead of a show; what was said before stays. */
  say(what: keyof Omit<TalkDict, 'at'>): void;
}
/** `null`: not a request of this kind, the next one is asked. Reading is quick and without the network. */
export type Reader = (text: string, lang: Language, last: Turn | null) => ((d: Doing) => Promise<void>) | null;
