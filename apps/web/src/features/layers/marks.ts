import type { JafariMap, LngLat } from '@jafari/maps';
import { useEffect, useRef } from 'react';
import { useLang } from '../../i18n';
import { ApiError, isAbort } from '../../lib/api';
import { type CatalogLayer, getMarks, isBase, type LayerMarks, layerParam, NO_MARKS } from '../../lib/catalog';
import { useDataset } from '../../lib/data';
import { seen } from '../../lib/geo';
import { MAX_LAYERS, useNav } from '../../lib/nav';
import { nextTry, PAUSES } from '../../lib/retry';
import { createStore, useStore } from '../../lib/store';
import { mapArea, useMap } from '../../map/controller';
import { MarkCache, type View, widen } from './cache';
import { isOn, useCatalog, useFilters } from './store';

interface State {
  /** By layer. The previous marks stay until the new ones are here. */
  shown: Readonly<Record<string, LayerMarks>>;
  loading: boolean;
  error: ApiError | null;
  /** After an error: the next attempt comes without a press. */
  waiting: boolean;
  /** The window the map stands at. */
  view: View | null;
}
export const marksStore = createStore<State>({ shown: {}, loading: false, error: null, waiting: false, view: null });
export const useMarks = <R>(select: (s: State) => R) => useStore(marksStore, select);

/** The window of the whole map, under the sheet as well: closing it must not show a hole. */
export function windowOf(map: JafariMap): View | null {
  const a = mapArea();
  const pts: LngLat[] = [];
  // Tilted or as a globe, the corners may look past the earth: points between them still see it.
  for (let i = 0; i <= 4; i++)
    for (let j = 0; j <= 4; j++) {
      const p = map.unproject([(a.width * i) / 4, (a.height * j) / 4]);
      if (p.every(Number.isFinite)) pts.push(p);
    }
  if (pts.length < 3) return null;
  const [w, s, e, n] = seen(pts, map.camera().center);
  const bbox: View['bbox'] = [w, Math.max(-85, s), e, Math.min(85, n)];
  return bbox[2] > bbox[0] && bbox[3] > bbox[1] ? { bbox, zoom: Math.floor(map.camera().zoom) } : null;
}

const cache = new MarkCache();

/** Loads the objects of the layers that are on: one request for all of them once the map has stopped. */
export function useMarkLoader() {
  const map = useMap();
  const dataset = useDataset();
  const lang = useLang();
  const list = useCatalog((s) => s.catalog?.layers);
  const choices = useNav((n) => n.layers);
  const filters = useFilters();
  const view = useMarks((s) => s.view);

  useEffect(() => {
    if (!map) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      const next = windowOf(map);
      if (JSON.stringify(next) !== JSON.stringify(marksStore.get().view)) marksStore.set({ view: next });
    };
    // Steps of the wheel and of the keys end one by one: wait for the last.
    const off = map.on('moveend', () => {
      clearTimeout(timer);
      timer = setTimeout(look, 180);
    });
    const resized = new ResizeObserver(look);
    const el = document.getElementById('map');
    if (el) resized.observe(el);
    look();
    return () => {
      off();
      clearTimeout(timer);
      resized.disconnect();
      marksStore.set({ view: null });
    };
  }, [map]);

  const wanted = (list ?? []).filter((l) => !isBase(l) && !l.statistics && l.geometry !== 'raster' && isOn(l, choices)).slice(0, MAX_LAYERS);
  // Layers that are not shown from here take no place.
  const among = Math.max(1, wanted.filter((l) => view && view.zoom >= Math.floor(l.minZoom)).length);
  const lookOf = (l: CatalogLayer) => [l.id, l.version, choices[l.id], (filters[l.id] ?? '').trim()];
  const besides = (l: CatalogLayer) => wanted.filter((o) => o !== l && l.sameEvent && o.sameEvent === l.sameEvent && view && view.zoom >= Math.floor(o.minZoom));
  // What a layer shows depends on the layers that may show the same events.
  const keyOf = (l: CatalogLayer) => JSON.stringify([among, dataset?.id, ...lookOf(l), besides(l).map(lookOf), lang]);
  const running = useRef<{ what: string; ctl: AbortController } | null>(null);
  const retry = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const signature = view && dataset && list ? wanted.map(keyOf).join() : null;

  useEffect(() => {
    if (!view || !dataset || signature === null) return;
    clearTimeout(retry.current);
    let tries = 0;
    const run = () => {
      const shown: Record<string, LayerMarks> = {};
      const missing: CatalogLayer[] = [];
      for (const l of wanted) {
        if (view.zoom < Math.floor(l.minZoom)) continue;
        const hit = cache.find(keyOf(l), view);
        if (!hit) missing.push(l);
        const marks = hit ?? marksStore.get().shown[l.id];
        if (marks) shown[l.id] = marks;
      }
      const same = Object.keys(shown).length === Object.keys(marksStore.get().shown).length && Object.entries(shown).every(([k, v]) => marksStore.get().shown[k] === v);
      if (!same) marksStore.set({ shown });
      if (!missing.length) {
        running.current?.ctl.abort();
        running.current = null;
        marksStore.set({ loading: false, error: null });
        return;
      }
      const what = JSON.stringify([view, missing.map(keyOf)]);
      if (running.current?.what === what) return;
      running.current?.ctl.abort();
      const ctl = new AbortController();
      const mine = (running.current = { what, ctl });
      marksStore.set({ loading: true });
      const area: View = { bbox: widen(view.bbox), zoom: view.zoom };
      // The filter by name is common to a request: a filtered layer is asked for apart.
      const byFilter = new Map<string, CatalogLayer[]>();
      for (const l of missing) {
        const q = (filters[l.id] ?? '').trim();
        byFilter.set(q, [...(byFilter.get(q) ?? []), l]);
      }
      let partial = false;
      Promise.all(
        [...byFilter].map(async ([q, group]) => {
          const apart = [...new Set(group.flatMap(besides))].filter((l) => !group.includes(l));
          const beside = apart.map((l) => {
            const choice = choices[l.id];
            return { layer: l.id, categories: typeof choice === 'object' ? choice : [], q: (filters[l.id] ?? '').trim() };
          });
          const found = await getMarks({ dataset: dataset.id, layers: group.map((l) => layerParam(l.id, choices[l.id] ?? true)), ...area, among, beside, q, lang }, ctl.signal);
          if (ctl.signal.aborted) return;
          const next = { ...marksStore.get().shown };
          for (const l of group) {
            const marks = { ...(found[l.id] ?? NO_MARKS), grid: { zoom: view.zoom, among } };
            if (marks.partial) partial = true;
            else cache.put(keyOf(l), area, marks);
            next[l.id] = marks;
          }
          marksStore.set({ shown: next });
        }),
      ).then(
        () => {
          if (running.current === mine) running.current = null;
          if (ctl.signal.aborted) return;
          marksStore.set({ loading: false, error: null });
          // The rest of the map is still being counted. It is a good answer, so asking goes on, but seldom.
          if (partial) retry.current = setTimeout(run, (PAUSES[tries++] ?? 60) * 1000);
        },
        (e: unknown) => {
          if (running.current === mine) running.current = null;
          if (ctl.signal.aborted || isAbort(e)) return;
          const error = e instanceof ApiError ? e : new ApiError('client', 0, String(e));
          const pause = error.code === 'preparing' ? nextTry(error, tries++) : Math.max(20, error.retryAfter ?? 0) * 1000;
          marksStore.set({ loading: false, error, waiting: pause !== null });
          // What is on the map stays; the next attempt comes by itself.
          if (pause !== null) retry.current = setTimeout(run, pause);
        },
      );
    };
    run();
    retryNow = () => {
      clearTimeout(retry.current);
      tries = 0;
      run();
    };
    return () => clearTimeout(retry.current);
    // `signature` stands for the layers, their choices, filters and versions.
  }, [view, signature, dataset]);
  useEffect(
    () => () => {
      running.current?.ctl.abort();
      marksStore.set({ shown: {}, loading: false, error: null });
    },
    [],
  );
}

let retryNow = () => {};
export const retryMarks = () => retryNow();
