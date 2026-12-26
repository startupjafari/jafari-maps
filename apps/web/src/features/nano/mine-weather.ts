import type { LngLat } from '@jafari/maps';
import { getForecast } from '../../lib/catalog';
import { catalogStore } from '../layers/store';
import { fieldOf, modelsOf } from '../weather/store';
import { fieldAt } from './answers';
import { type Hour, hoursOf } from './judge';
import { calmly, each } from './mine-events';

/** The grid of the model, degrees. A place is asked about by its cell: what is sent tells nobody the address. */
const GRID = 0.25;
/** From here on pictures of numbers cost less than a request for each cell. */
const CELLS = 24;
const FIELDS = ['temperature', 'gusts', 'precipitation'] as const;
export type Field = (typeof FIELDS)[number];
const PART: Record<Field, 'temperature' | 'gusts' | 'rain'> = { temperature: 'temperature', gusts: 'gusts', precipitation: 'rain' };

export interface Weather {
  /** One for each object, in time; `null`: the forecast does not say. */
  hours: (Hour[] | null)[];
  requests: number;
  /** Some hours or cells did not come. */
  whole: boolean;
}
/** The forecast between two moments for many objects: neighbours share a cell and its request. `null`: there is no forecast on this server. */
export async function weatherOf(points: readonly LngLat[], from: number, to: number, need: readonly Field[], signal: AbortSignal): Promise<Weather | null> {
  const model = modelsOf(catalogStore.get().catalog?.layers ?? []).entries().next().value;
  if (!model) return null;
  const [source, layers] = model;
  const cells = new Map<string, { at: LngLat; of: number[] }>();
  points.forEach(([lon, lat], i) => {
    const at: LngLat = [Math.round(lon / GRID) * GRID, Math.round(lat / GRID) * GRID];
    const cell = cells.get(`${at}`);
    if (cell) cell.of.push(i);
    else cells.set(`${at}`, { at, of: [i] });
  });
  const list = [...cells.values()];
  const hours: Weather['hours'] = points.map(() => null);
  const failed = (e: unknown) => {
    if (signal.aborted) throw e;
    return null;
  };
  if (list.length <= CELLS) {
    await each(list, 4, async (c) => {
      const f = await calmly(() => getForecast(source, c.at, signal), signal).catch(failed);
      const some = f && hoursOf(f).filter((h) => h.at >= from && h.at <= to);
      if (some?.length) for (const i of c.of) hours[i] = some;
    });
    return hours.some((h) => h) ? { hours, requests: list.length, whole: hours.every((h) => h) } : null;
  }
  const jobs = need.flatMap((field) => {
    const l = layers.find((x) => fieldOf(x) === field);
    return (l?.raster?.times ?? []).filter((t) => t.at >= from && t.at <= to).map((t) => ({ field, at: t.at, version: l!.raster!.version }));
  });
  if (!jobs.length) return null;
  const times = [...new Set(jobs.map((j) => j.at))].sort((a, b) => a - b);
  const made = list.map(() => times.map((at): Hour => ({ at, temperature: null, wind: null, gusts: null, rain: null, clouds: null })));
  const centres = list.map((c) => c.at);
  let got = 0;
  await each(jobs, 4, async (j) => {
    const values = await calmly(() => fieldAt({ source, version: j.version, field: j.field, at: j.at }, centres, signal, GRID), signal).catch(failed);
    if (!values) return;
    got++;
    const k = times.indexOf(j.at);
    values.forEach((v, i) => (made[i]![k]![PART[j.field]] = v));
  });
  if (!got) return null;
  list.forEach((c, i) => {
    for (const o of c.of) hours[o] = made[i]!;
  });
  return { hours, requests: jobs.length, whole: got === jobs.length };
}
