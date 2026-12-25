import type { FlowOverlay, LngLat } from '@jafari/maps';
import type { FeatureCollection } from '../../lib/geofiles';
import { load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';

/** A layer of the organization, or a file of this browser, whose lines carry a number: each of them is a flow. */
export interface Flow {
  /** Number of the object in the file. */
  index: number;
  name: string;
  value: number;
  line: LngLat[];
}

/** Numbers the lines have, the one most lines have first. */
export function numbersOf(data: FeatureCollection): { key: string; lines: number }[] {
  const found = new Map<string, number>();
  for (const f of data.features)
    if (f.geometry.type === 'LineString')
      for (const [k, v] of Object.entries(f.properties)) if (k !== 'name' && typeof v === 'number') found.set(k, (found.get(k) ?? 0) + 1);
  return [...found].map(([key, lines]) => ({ key, lines })).sort((a, b) => b.lines - a.lines || (a.key < b.key ? -1 : 1));
}
export const linesOf = (data: FeatureCollection) => data.features.filter((f) => f.geometry.type === 'LineString').length;

/** The largest first. A line without the number, with zero or less has no width to draw: it is counted, not shown. */
export function flowsOf(data: FeatureCollection, key: string): { flows: Flow[]; without: number } {
  const flows: Flow[] = [];
  let without = 0;
  data.features.forEach((f, index) => {
    if (f.geometry.type !== 'LineString') return;
    const value = f.properties[key];
    if (typeof value === 'number' && value > 0) flows.push({ index, name: f.properties.name ?? '', value, line: f.geometry.coordinates });
    else without += 1;
  });
  return { flows: flows.sort((a, b) => b.value - a.value), without };
}

/** The engine takes no more of either; the smallest are left out and the panel says how many. */
const MOST = { lines: 10_000, points: 200_000 };
export function fitting(flows: readonly Flow[], most = MOST): Flow[] {
  let points = 0;
  const out: Flow[] = [];
  for (const f of flows) {
    points += f.line.length;
    if (out.length === most.lines || points > most.points) break;
    out.push(f);
  }
  return out;
}

export const WIDEST = 14;
const THINNEST = 1.5;
/** Proportional to the value; what would not be seen any more has the least width, and the legend says so. */
export const widthOf = (value: number, max: number) => Math.max(THINNEST, (value / max) * WIDEST);

/** Orange beside the blue of the cells: docs/MAP_ENGINE.md. */
export const FLOW = { dark: '#e76624', light: '#d9480f' } as const;

/** Two points say only from where to where: an arc. More of them are the way itself and lie on the ground. */
export function drawFlows(flows: readonly Flow[], theme: 'dark' | 'light', casing: string): { arcs: FlowOverlay | null; ways: FlowOverlay | null; of: { arcs: Flow[]; ways: Flow[] } } {
  const max = flows[0]?.value ?? 1;
  // The largest last: it lies above.
  const up = [...flows].reverse();
  const of = { arcs: up.filter((f) => f.line.length === 2), ways: up.filter((f) => f.line.length > 2) };
  const overlay = (some: Flow[], arc: boolean): FlowOverlay | null =>
    some.length ? { type: 'flows', coordinates: some.map((f) => f.line), widths: some.map((f) => widthOf(f.value, max)), color: FLOW[theme], arc, order: 8, outline: { color: casing, width: 1 } } : null;
  return { arcs: overlay(of.arcs, true), ways: overlay(of.ways, false), of };
}

// ------------------------------------------------------------------ choice --

interface Choice {
  layer: string | null;
  /** `null`: the one most lines have. */
  key: string | null;
}
const isChoice = (v: unknown): v is Choice => typeof v === 'object' && v !== null && 'layer' in v && 'key' in v && [v.layer, v.key].every((x) => x === null || typeof x === 'string');
/** Kept in this browser: a layer is known to its organization only, a link would show nobody else anything. */
export const flowChoice = createStore<Choice>(load('flows', isChoice, { layer: null, key: null }));
flowChoice.subscribe(() => save('flows', flowChoice.get()));
export const useFlowChoice = () => useStore(flowChoice, (s) => s);

/** A line that is a flow is not drawn once more as a line of its layer. */
export const restOf = (data: FeatureCollection, key: string): FeatureCollection => {
  const drawn = new Set(fitting(flowsOf(data, key).flows).map((f) => f.index));
  return { ...data, features: data.features.filter((_, i) => !drawn.has(i)) };
};
