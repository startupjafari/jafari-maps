import type { JafariMap } from '@jafari/maps';
import { type CatalogLayer, type ModelTime, timeFor } from '../../lib/catalog';
import { nav, useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { useNow } from '../layers/Fresh';
import { catalogStore, isOn, useCatalog } from '../layers/store';

interface Time {
  /** `null`: the nearest that is not over. */
  at: number | null;
  /** The one that is being loaded or blended in. */
  ahead: number | null;
  /** More of the next picture than of this one is seen. */
  half: boolean;
  playing: boolean;
}
/** One time for all layers of the forecast: they are looked at together. Not in the address: tomorrow it would be of the past. */
export const time = createStore<Time>({ at: null, ahead: null, half: false, playing: false });
/** How much of the next picture is seen, 0..1. Apart: it changes with every frame and only the map looks at it. */
export const mix = createStore<{ t: number }>({ t: 0 });

export const isForecast = (l: CatalogLayer) => l.geometry === 'raster' && !!l.raster?.times.length && !l.raster.now && !l.closed;
/** One picture for the next hour or so: there is no time to choose, and it is not the weather. */
export const isNearFuture = (l: CatalogLayer) => l.geometry === 'raster' && !!l.raster?.now && l.raster.times.length > 0 && !l.closed;
/** The sources of forecasts with their layers. */
export function modelsOf(layers: readonly CatalogLayer[]): Map<string, CatalogLayer[]> {
  const out = new Map<string, CatalogLayer[]>();
  for (const l of layers) if (isForecast(l)) out.set(l.source?.id ?? l.id, [...(out.get(l.source?.id ?? l.id) ?? []), l]);
  return out;
}
/** Of pressure, the tier of the clouds and so on: what the picture is of. */
export const fieldOf = (l: CatalogLayer) => l.raster?.field ?? l.raster?.layer ?? l.id;

/** The time in words belongs to the picture that is seen best. */
export function useForecastTime(l: CatalogLayer | undefined): ModelTime | null {
  const at = useStore(time, (s) => (s.half ? s.ahead : s.at));
  return timeFor(l?.raster?.times ?? [], at, useNow());
}
export const usePlaying = () => useStore(time, (s) => s.playing);

const onMap = () => (catalogStore.get().catalog?.layers ?? []).filter((l) => isForecast(l) && isOn(l, nav.get().layers));
/** The layers of a model that are on, in the order of the catalogue. */
export function useForecasts(): CatalogLayer[] {
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const choices = useNav((n) => n.layers);
  return layers.filter((l) => isForecast(l) && isOn(l, choices));
}

export function useNearFuture(): CatalogLayer[] {
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const choices = useNav((n) => n.layers);
  return layers.filter((l) => isNearFuture(l) && isOn(l, choices));
}

export function chooseTime(at: number) {
  stop();
  time.set({ at });
}

// ------------------------------------------------------------------- playing --

/** A picture is seen at least so long. */
const STEP = 1100;
/** A slow server does not stop the clock for ever. */
const WAIT = 8000;
export const BLEND = 600;
let running: AbortController | null = null;

export function stop() {
  running?.abort();
  running = null;
  time.set({ playing: false, ahead: null, half: false });
  mix.set({ t: 0 });
}

/** Resolves early when it is called off: the caller looks at the signal. */
const after = (ms: number, s: AbortSignal, or?: (done: () => void) => () => void) =>
  new Promise<void>((done) => {
    const end = () => {
      clearTimeout(timer);
      off?.();
      s.removeEventListener('abort', end);
      done();
    };
    const timer = setTimeout(end, ms);
    const off = or?.(end);
    s.addEventListener('abort', end);
  });

const blend = (s: AbortSignal) =>
  new Promise<void>((done) => {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return done();
    const began = performance.now();
    const step = (now: number) => {
      if (s.aborted) return done();
      const t = Math.min(1, Math.max(0, (now - began) / BLEND));
      mix.set({ t });
      if (t >= 0.5) time.set({ half: true });
      if (t < 1) requestAnimationFrame(step);
      else done();
    };
    requestAnimationFrame(step);
  });

/** From the time that is shown to the last one; from the last one, all over again. */
export async function play(map: JafariMap) {
  const from = timeFor(onMap()[0]?.raster?.times ?? [], time.get().at, Date.now());
  stop();
  if (!from) return;
  const s = (running = new AbortController()).signal;
  const all = onMap()[0]!.raster!.times;
  const again = from === all.at(-1);
  time.set({ playing: true, at: again ? all[0]!.at : from.at });
  // The first picture before the second: they would share the line, and the old one is dropped after a while.
  if (again) await after(WAIT, s, (done) => map.on('idle', done));
  while (!s.aborted) {
    // A new run may come in the meantime, or the layer may be turned off.
    const times = onMap()[0]?.raster?.times ?? [];
    const i = times.findIndex((t) => t.at === time.get().at);
    const next = i < 0 ? undefined : times[i + 1];
    if (!next) break;
    time.set({ ahead: next.at });
    await Promise.all([after(STEP, s), after(WAIT, s, (done) => map.on('idle', done))]);
    if (s.aborted) return;
    await blend(s);
    if (s.aborted) return;
    time.set({ at: next.at, ahead: null, half: false });
    mix.set({ t: 0 });
  }
  if (!s.aborted) stop();
}
document.addEventListener('visibilitychange', () => {
  if (document.hidden && time.get().playing) stop();
});
