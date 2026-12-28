import type { JafariMap, Language, LngLat, Shot } from '@jafari/maps';
import type { TalkDict } from '../../i18n/nano-talk';
import type { LucideIcon } from 'lucide-react';
import type { ComponentType } from 'react';
import type { LayerChoices, Sky } from '../../lib/nav';
import type { Move } from './camera';
import type { Chosen } from './doubt';
import type { Fact, Place } from './facts';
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

/** Where an answer comes from. Written by who counted it, never guessed afterwards: "why this answer?" shows it word for word. */
export interface How {
  /** Whose data, and of what time: a date of the source as the user reads it, or milliseconds. Unknown time is left out. */
  sources: readonly { name: string; at?: string | number }[];
  /** How it was counted, in one or two sentences with the real thresholds and radii. */
  method?: string;
  /** The numbers that went into it, in order. */
  steps?: readonly { name: string; value: string }[];
  /** What it does not know or leaves out. */
  limits?: string;
}

/** An answer in words. Numbers are always of the data of the map or of a file of the user, never of a model. */
export interface Answer {
  /** The main thing in one line. */
  title: string;
  /** One to three sentences; also what is read aloud. */
  text: string;
  /** A table, the best first; a press flies to the place, asks what is written in `ask`, or does `run`. */
  rows?: readonly { name: string; value: string; place?: Place; ask?: string; run?: () => void }[];
  /** Answers to the other questions of the same phrase, under this one. */
  more?: readonly Answer[];
  /** Whose data these are and how old, or a warning that a model has written it. */
  note?: string;
  /** Said to "why this answer?". */
  how?: How;
  /** Written by a model, not taken from the data. */
  model?: boolean;
  /** Of a file of the user: never shown to a model. */
  own?: boolean;
  /** What else can be done with it, at the foot of the panel; the first is the main one. */
  actions?: readonly { label: string; icon: LucideIcon; run(): void }[];
  /** How it is filmed: not every answer is a show. */
  reel?(): Reel;
  /** Stands right under the title: the clock of what is shown on the map. */
  lead?: ComponentType;
  /** More than words and rows, between them and the note. Loaded with its answer. */
  view?: ComponentType;
}

/** One scene of a show as it is filmed. */
export interface ReelScene {
  stop: Stop;
  shots(from: { center: LngLat; zoom: number }): Shot[];
  /** Then the planet turns for so long, ms, by so many degrees a second. */
  turns?: number;
  speed?: number;
  topic?: Topic | null;
  /** Before every picture: how much of the scene has passed, from 0 to 1. */
  tick?(k: number): void;
}
export interface Reel {
  title: string;
  sub: string;
  scenes: readonly ReelScene[];
  /** Asked for only when the recording begins and when it is over. */
  before?(): void;
  after?(): void;
}

/** A part of a story: what is seen, and what is said of it. */
export interface Chapter {
  /** `null`: the whole planet. */
  place: Place | null;
  title: string;
  sub: string;
  say: string;
  facts: Fact[];
  note?: string;
  /** Layers that lie on the map here; without it nothing but the map. */
  topic?: Topic | null;
  /** How near and from what side; otherwise by the class of the place. */
  look?: { zoom: number; bearing: number };
  /** Seen from space. */
  far?: boolean;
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
  /** Clears the map of other layers and leads the camera over a place, or away from the planet. */
  stage(place: Place | null): Promise<void>;
  /** Everything as it was before these words. */
  keep(): void;
  /** There are no such data on this server. */
  fail(): void;
  /** Tells a story chapter by chapter; the planet turns while it is being put together. An empty one is not told. */
  story(load: Promise<Chapter[]>): Promise<void>;
  /** Moves the camera and leaves everything that was said and shown. `far`: 1 is the usual step. */
  move(moves: readonly Move[], far: number): Promise<void>;
  /** The same place at another time of the day; `null`: as it is now. */
  light(light: Light | null): Promise<void>;
  /** The last show all over again. */
  again(): Promise<void>;
  /** Carries out several orders one after the other. */
  steps(list: readonly string[]): void;
  /** Layers of the user: they stay when Nano is closed, unlike those of a show. */
  lasting(change: (now: { layers: LayerChoices; sky: Sky }) => { layers: LayerChoices; sky: Sky }): void;
  /** To the next stop of the last show, to the one before, or on to its end. */
  go(to: 'next' | 'back' | 'on'): Promise<void>;
  /** A short word instead of a show; what was said before stays. */
  say(what: keyof Omit<TalkDict, 'at'>): void;
}
/** `null`: not a request of this kind, the next one is asked. Reading is quick and without the network. */
export type Reader = (text: string, lang: Language, last: Turn | null) => ((d: Doing) => Promise<void>) | null;
