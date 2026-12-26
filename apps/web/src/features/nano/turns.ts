import type { JafariMap, Language } from '@jafari/maps';
import type { Place } from './facts';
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
  /** A table, the best first; a press flies to the place, or asks what is written in `ask`. */
  rows?: readonly { name: string; value: string; place?: Place; ask?: string }[];
  /** Whose data these are and how old, or a warning that a model has written it. */
  note?: string;
  /** Written by a model, not taken from the data. */
  model?: boolean;
  /** Of a file of the user: never shown to a model. */
  own?: boolean;
}

export interface Doing {
  map: JafariMap;
  text: string;
  lang: Language;
  signal: AbortSignal;
  last: Turn | null;
  /** Flies over the places with their numbers and layers of the topic. Throws when the user has left. */
  tour(places: readonly Place[], topic: Topic | null, versus?: boolean): Promise<void>;
  /** Runs a plan as if the model had told it. */
  run(plan: Plan): Promise<void>;
  answer(a: Answer): void;
}
/** `null`: not a request of this kind, the next one is asked. Reading is quick and without the network. */
export type Reader = (text: string, lang: Language, last: Turn | null) => ((d: Doing) => Promise<void>) | null;
