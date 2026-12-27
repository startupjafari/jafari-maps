import type { Language, LngLat } from '@jafari/maps';
import { createStore, useStore } from '../../lib/store';
import type { BizAsk } from './biz-read';
import type { Branches } from './biz-data';
import type { Place } from './facts';

export interface BizPainted {
  /** Zones, territories or districts, one colour for each. */
  areas: { rings: LngLat[][]; color: string }[];
  /** Cells of H3. */
  cells: { ids: string[]; colors: string[] } | null;
  /** Of a chain on the map. */
  rivals: LngLat[];
  /** Beside the branches: what the rows are about. */
  spots: LngLat[];
  legend: { color: string; text: string }[];
}
interface State {
  ask: BizAsk | null;
  lang: Language;
  branches: Branches | null;
  town: Place | null;
  km: number;
  minutes: number;
  roads: boolean;
  into: number;
  /** Number of the branch that is closed. */
  which: number | null;
  painted: BizPainted;
  counting: boolean;
}
export const CLEAN: BizPainted = { areas: [], cells: null, rivals: [], spots: [], legend: [] };
export const biz = createStore<State>({ ask: null, lang: 'ru', branches: null, town: null, km: 1.5, minutes: 10, roads: false, into: 3, which: null, painted: CLEAN, counting: false });
export const useBiz = <R>(select: (s: State) => R) => useStore(biz, select);
