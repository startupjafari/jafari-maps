import type { LngLat } from '@jafari/maps';
import { createStore, useStore } from '../../lib/store';

export type MeasureKind = 'distance' | 'area';
/** Outlives the sheet: the figure stays while the user looks something up. */
export const measure = createStore<{ kind: MeasureKind; points: LngLat[] }>({ kind: 'distance', points: [] });
export const useMeasure = <R>(select: (s: { kind: MeasureKind; points: LngLat[] }) => R) => useStore(measure, select);
