import type { Language, LngLat } from '@jafari/maps';
import { createStore, useStore } from '../../lib/store';
import type { Paint } from './land-jobs';
import { type Weights, WEIGHTS } from './land-math';
import type { LandAsk } from './land-read';
import type { Model } from './land-model';

/** What the person may change under the answer. */
export interface Params {
  above: number;
  target: number;
  km: number;
  mhz: number | null;
  level: number | null;
  /** Rise over run. */
  than: number;
  height: number;
  weights: Weights;
  /** Of a model from a file: degrees clockwise, and how many times larger. */
  turn: number;
  scale: number;
}
export interface Painted {
  areas: readonly Paint[];
  lines: readonly { tone: 'way' | 'line'; line: LngLat[] }[];
  /** Places of the rows, with their numbers. */
  spots: readonly LngLat[];
}
interface State {
  ask: LandAsk | null;
  lang: Language;
  points: readonly LngLat[];
  names: readonly (string | null)[];
  params: Params;
  painted: Painted;
  counting: boolean;
  model: Model | null;
}
export const NOTHING: Painted = { areas: [], lines: [], spots: [] };
export const PARAMS: Params = { above: 2, target: 0, km: 10, mhz: null, level: null, than: 0.05, height: 30, weights: WEIGHTS, turn: 0, scale: 1 };
export const land = createStore<State>({ ask: null, lang: 'ru', points: [], names: [], params: PARAMS, painted: NOTHING, counting: false, model: null });
export const useLand = <R>(select: (s: State) => R) => useStore(land, select);

/** What has to be on the map before it can be counted. `area`: an area may be drawn, without it the surroundings are taken. */
export type Need = 'one' | 'two' | 'line' | 'ring' | 'area';
export const needOf = (a: LandAsk): Need =>
  a.do === 'size' ? (a.of === 'area' ? 'ring' : a.to ? 'two' : 'line') : a.do === 'dig' || a.do === 'house' ? 'ring' : a.do === 'view' || a.do === 'mast' ? 'one' : a.do === 'slopes' || a.do === 'energy' ? 'area' : 'two';
export const LEAST: Record<Need, number> = { one: 1, two: 2, line: 2, ring: 3, area: 0 };
