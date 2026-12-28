import type { Bounds, WindField } from '@jafari/maps';
import { ApiError, isAbort } from '../../lib/api';
import type { CatalogLayer } from '../../lib/catalog';
import { load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { fieldOf } from './store';

/** Whether the wind moves over the forecast: asked for by the reader, kept in this browser. */
const choice = createStore<{ on: boolean }>({ on: load('wind', (v): v is boolean => typeof v === 'boolean', false) });
choice.subscribe(() => save('wind', choice.get().on));
export const useWindOn = () => useStore(choice, (s) => s.on);
export const setWindOn = (on: boolean) => choice.set({ on });

/** What there is to say of it, set by the part on the map. */
export type WindState = 'off' | 'loading' | 'shown' | 'none' | 'outside' | 'failed';
export const windState = createStore<{ is: WindState }>({ is: 'off' });

/** The wind of the model whose picture is on the map: both are of one run. */
export const windLayer = (layers: readonly CatalogLayer[], of: CatalogLayer | undefined) => of && layers.find((l) => l.source?.id === of.source?.id && fieldOf(l) === 'wind' && !!l.raster?.times.length && !l.closed);

export const windUrl = (l: CatalogLayer, at: number, bbox: Bounds) =>
  `/api/v1/sources/${encodeURIComponent(l.source?.id ?? l.id)}/fields/${encodeURIComponent(l.raster!.version)}/${encodeURIComponent(l.raster!.field ?? 'wind')}?${new URLSearchParams({ time: new Date(at).toISOString(), bbox: bbox.map((v) => +v.toFixed(5)).join(','), size: '256' })}`;

/** Fields of the last times and windows: the numbers of a version never change. */
const kept = new Map<string, WindField | null>();
const KEPT = 12;
export const known = (url: string) => kept.get(url);

/** `null`: the model has nothing here for this time. */
export async function getWind(url: string, signal: AbortSignal): Promise<WindField | null> {
  const old = kept.get(url);
  if (old !== undefined) return old;
  let res: Response;
  try {
    res = await fetch(url, { signal, credentials: 'same-origin' });
  } catch (e) {
    if (isAbort(e)) throw e;
    throw new ApiError('offline', 0, 'network error');
  }
  if (!res.ok) throw new ApiError('server', res.status, res.statusText, Number(res.headers.get('retry-after')) || null);
  let field: WindField | null = null;
  if (res.status !== 204) {
    const { readField, windOf } = await import('@jafari/maps');
    field = windOf(readField(await res.arrayBuffer()));
    // All of it is a gap: there is no wind to show, and to say so is better than an empty map.
    if (!field.east.some(Number.isFinite)) field = null;
  }
  kept.set(url, field);
  if (kept.size > KEPT) kept.delete(kept.keys().next().value!);
  return field;
}
