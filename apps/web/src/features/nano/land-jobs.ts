import type { LngLat } from '@jafari/maps';
import { around, beside, BEND, cellAt, cellOf, digOf, type Dig, type Grid, insideOf, KIND, type Look, type Patch, patchesOf, sightOf, slopesOf, sunShare, type Trace, traceOf, type Weights } from './land-math';

/* From the heights to what is told and painted. Runs in land-worker.ts. */

export type Tone = 'seen' | 'free' | 'touched' | 'cut' | 'fill' | 'fits' | 'best' | 'steep';
export interface Paint {
  tone: Tone;
  polygons: LngLat[][][];
}
export interface Plot {
  at: LngLat;
  /** Square metres, mean slope, and of what is asked: sunlight beside even ground, or metres above what is around. */
  area: number;
  slope: number;
  worth: number | null;
  ring: LngLat[];
}
export type Job =
  | { do: 'sight'; look: Look }
  | { do: 'dig'; ring: LngLat[]; level: number | null }
  | { do: 'slopes'; ring: LngLat[] | null; than: number; steeper: boolean }
  | { do: 'trace'; from: LngLat; to: LngLat; weights: Weights }
  | { do: 'sun' | 'wind'; ring: LngLat[] | null };
export type Done =
  | { do: 'sight'; circle: number; seen: number; touched: number; unknown: number; far: { m: number; bearing: number } | null; paint: Paint[] }
  | { do: 'dig'; dig: Dig | null; paint: Paint[] }
  | { do: 'plots'; land: number; water: number; fits: number; many: number; plots: Plot[]; paint: Paint[] }
  | { do: 'trace'; trace: Trace | null; paint: Paint[] };

/** Smaller spots are counted and not painted: thousands of them would only be noise on the map. */
const SPOT = 3;
const MOST = 4000;
const paint = (tone: Tone, list: readonly Patch[]): Paint => ({ tone, polygons: list.slice(0, MOST).map((p) => p.rings) });
/** Slopes a plant is built on, rise over run; a turbine stands on steeper ones, but its crane does not. */
const EVEN = { sun: 0.1, wind: 0.15 } as const;
const RISE = 20;
const HOMES = 500;

export function work(g: Grid, job: Job): Done {
  const [cx, cy] = cellOf(g);
  const cell = cx * cy;
  const size = g.columns * g.rows;
  if (job.do === 'sight') {
    const sight = sightOf(g, job.look);
    const start = cellAt(g, job.look.at);
    const count = [0, 0, 0, 0, 0];
    let far: { m: number; i: number } | null = null;
    sight.forEach((s, i) => {
      count[s]!++;
      if (s !== 1 && s !== 2) return;
      const m = Math.hypot(((i % g.columns) - (start % g.columns)) * cx, (Math.floor(i / g.columns) - Math.floor(start / g.columns)) * cy);
      if (!far || m > far.m) far = { m, i };
    });
    const [none, touched, free, , unknown] = count as [number, number, number, number, number];
    const end = far as { m: number; i: number } | null;
    const bearing = end ? (Math.atan2(((end.i % g.columns) - (start % g.columns)) * cx, (Math.floor(start / g.columns) - Math.floor(end.i / g.columns)) * cy) * 180) / Math.PI : 0;
    return {
      do: 'sight',
      circle: (none + touched + free + unknown) * cell, seen: free * cell, touched: touched * cell, unknown: unknown * cell,
      far: end && { m: end.m, bearing: (bearing + 360) % 360 },
      paint: [paint(job.look.mhz ? 'free' : 'seen', patchesOf(g, (i) => sight[i] === 2, SPOT)), ...(job.look.mhz ? [paint('touched', patchesOf(g, (i) => sight[i] === 1, SPOT))] : [])],
    };
  }
  if (job.do === 'dig') {
    const dig = digOf(g, job.ring, job.level);
    if (!dig) return { do: 'dig', dig, paint: [] };
    const inside = insideOf(g, job.ring);
    const side = (up: boolean) => patchesOf(g, (i) => !!inside[i] && g.heights[i]! > dig.level === up, SPOT);
    return { do: 'dig', dig, paint: [paint('cut', side(true)), paint('fill', side(false))] };
  }
  if (job.do === 'trace') return { do: 'trace', trace: traceOf(g, job.from, job.to, job.weights), paint: [] };

  const inside = job.ring && insideOf(g, job.ring);
  const { slope, aspect } = slopesOf(g);
  const kind = (i: number) => g.cover?.[i] ?? 0;
  let [land, water] = [0, 0];
  for (let i = 0; i < size; i++) {
    if ((inside && !inside[i]) || Number.isNaN(slope[i]!)) continue;
    // A bridge is not a plot either.
    if (kind(i) & KIND.water) water++;
    else land++;
  }
  const mine = (i: number) => (!inside || !!inside[i]) && !Number.isNaN(slope[i]!) && !(kind(i) & KIND.water);
  const plot = (p: Patch, on: (i: number) => boolean, worth: ((i: number) => number) | null): Plot => {
    // The cells of the patch again: its outline is enough to find them.
    const cells = insideOf(g, p.rings[0]!);
    let [n, s, w] = [0, 0, 0];
    cells.forEach((v, i) => {
      if (v && on(i)) [n, s, w] = [n + 1, s + slope[i]!, w + (worth?.(i) ?? 0)];
    });
    return { at: p.at, area: p.cells * cell, slope: s / n, worth: worth && w / n, ring: p.rings[0]! };
  };
  const PLOTS = 8;
  if (job.do === 'slopes') {
    const on = (i: number) => mine(i) && slope[i]! > job.than === job.steeper;
    const all = patchesOf(g, on, SPOT);
    const large = all.filter((p) => p.cells * cell >= 10_000);
    let fits = 0;
    for (let i = 0; i < size; i++) if (on(i)) fits++;
    return { do: 'plots', land: land * cell, water: water * cell, fits: fits * cell, many: large.length, plots: large.slice(0, PLOTS).map((p) => plot(p, on, null)), paint: [paint(job.steeper ? 'steep' : 'fits', all)] };
  }
  const least = Math.max(1, Math.ceil(20_000 / cell));
  let on: (i: number) => boolean;
  let worth: (i: number) => number;
  if (job.do === 'sun') {
    const lat = (g.bbox[1] + g.bbox[3]) / 2;
    // Slopes by half a per cent, sides by ten degrees: a table instead of a year for every cell.
    const table = new Map<number, number>();
    worth = (i) => {
      const [a, b] = [Math.round(slope[i]! * 200), Math.round(aspect[i]! / 10) % 36];
      const key = a * 36 + b;
      let v = table.get(key);
      if (v === undefined) table.set(key, (v = sunShare(lat, a / 200, b * 10)));
      return v;
    };
    on = (i) => mine(i) && slope[i]! <= EVEN.sun && !kind(i) && worth(i) >= 0.97;
  } else {
    const mean = around(g, Math.max(2, Math.round(1500 / Math.min(cx, cy))));
    const homes = beside(g, KIND.built, Math.ceil(HOMES / Math.min(cx, cy)));
    worth = (i) => g.heights[i]! - mean[i]!;
    on = (i) => mine(i) && slope[i]! <= EVEN.wind && worth(i) >= RISE && !homes[i] && !(kind(i) & KIND.forest);
  }
  const flags = Uint8Array.from({ length: size }, (_, i) => (on(i) ? 1 : 0));
  const all = patchesOf(g, (i) => !!flags[i], least);
  const fits = all.reduce((n, p) => n + p.cells, 0) * cell;
  const shown = new Uint8Array(size);
  if (job.do === 'sun') for (let i = 0; i < size; i++) shown[i] = flags[i] && worth(i) >= 1.03 ? 1 : 0;
  return {
    do: 'plots',
    land: land * cell, water: water * cell, fits, many: all.length,
    plots: all.slice(0, PLOTS).map((p) => plot(p, (i) => !!flags[i], worth)),
    paint: [paint('fits', all), ...(job.do === 'sun' ? [paint('best', patchesOf(g, (i) => !!shown[i], least))] : [])],
  };
}
export const bendOf = (mhz: number | null | undefined) => (mhz ? BEND.radio : BEND.light);
