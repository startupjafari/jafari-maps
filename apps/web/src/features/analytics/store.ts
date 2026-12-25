import type { JafariMap, LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { useEffect, useState } from 'react';
import { t } from '../../i18n';
import { ApiError, isAbort } from '../../lib/api';
import type { CatalogLayer } from '../../lib/catalog';
import { useDataset } from '../../lib/data';
import { type Hexes, type LayerChoice, MAX_LAYERS, type Measure, nav, refine, useNav } from '../../lib/nav';
import { marksTry, PAUSES } from '../../lib/retry';
import { createStore, useStore } from '../../lib/store';
import { useMap } from '../../map/controller';
import { windowOf } from '../layers/marks';
import { followCatalog, isOn, useCatalog } from '../layers/store';
import { getHexes, type HexRequest } from './api';
import { DEEPER, HEAT_MEASURES, type HexAnswer, ofObjects, ofPeople, snapped, type Window } from './model';

/** Things that can be counted: a picture has no objects, territories have values of their own. */
export const countable = (l: CatalogLayer) => l.geometry !== 'raster' && !l.statistics && !l.closed && !(l.origin === 'source' && l.status === 'empty');
export const isPeople = (l: CatalogLayer) => l.origin === 'source' && l.theme === 'population' && l.geometry === 'area' && l.status !== 'empty';

// ------------------------------------------------------------------ choice --

export const NOTHING: Hexes = { look: 'cells', measure: 'count', layers: {} };
/** What was chosen before it was taken off the map, and what is typed into the filters: not in the address. */
const memory = createStore<{ last: Hexes | null; words: Readonly<Record<string, string>> }>({ last: null, words: {} });
export const useWords = () => useStore(memory, (s) => s.words);
export const setWords = (id: string, q: string) => memory.set({ words: { ...memory.get().words, [id]: q } });

/** Before the first choice: the layers of the map are what the person is looking at. */
function seed(layers: readonly CatalogLayer[]): Hexes {
  const { layers: choices } = nav.get();
  const on = layers.filter((l) => countable(l) && !isPeople(l) && l.id in choices && isOn(l, choices)).slice(0, MAX_LAYERS);
  return { ...NOTHING, layers: Object.fromEntries(on.map((l) => [l.id, choices[l.id]!])) };
}
export function useChoice(): { on: boolean; hexes: Hexes } {
  const now = useNav((n) => n.hexes);
  const last = useStore(memory, (s) => s.last);
  const layers = useCatalog((s) => s.catalog?.layers);
  const [first, setFirst] = useState<Hexes | null>(null);
  useEffect(() => {
    if (layers && !first) setFirst(seed(layers));
  }, [layers, first]);
  return { on: !!now, hexes: now ?? last ?? first ?? NOTHING };
}
export function choose(hexes: Hexes) {
  // Heat of a rate has no meaning: the nearest measure that has one.
  const measure: Measure = hexes.look === 'heat' && !HEAT_MEASURES.includes(hexes.measure) ? (ofObjects(hexes.measure) ? 'count' : 'population') : hexes.measure;
  const next = { ...hexes, measure };
  memory.set({ last: next });
  refine({ hexes: next });
}
/** Objects of no layer: there is nothing to count, so nothing is on the map. */
export const isEmpty = (h: Hexes) => ofObjects(h.measure) && !Object.keys(h.layers).length;
export function takeOff() {
  memory.set({ last: nav.get().hexes ?? memory.get().last });
  refine({ hexes: null });
  hexStore.set({ cell: null });
}
export function chooseLayer(hexes: Hexes, id: string, choice: LayerChoice) {
  const { [id]: _, ...rest } = hexes.layers;
  if (choice !== false && !(id in hexes.layers) && Object.keys(rest).length >= MAX_LAYERS) return void toast(t().catalog.limit(MAX_LAYERS), { tone: 'error' });
  // The order stays: the address does not change without a reason.
  const measure = ofObjects(hexes.measure) ? hexes.measure : 'count';
  const next = { ...hexes, measure, layers: choice === false ? rest : { ...hexes.layers, [id]: choice } };
  if (!isEmpty(next)) return choose(next);
  // The last layer is off: the plate leaves the map with it.
  takeOff();
  memory.set({ last: next });
}

// ------------------------------------------------------------------ answer --

export interface Shown {
  data: HexAnswer;
  /** Of these, not of what is chosen since. */
  look: Hexes['look'];
  measure: Measure;
  at: Window;
}
interface State {
  shown: Shown | null;
  loading: boolean;
  error: ApiError | null;
  /** The next attempt comes without a press. */
  waiting: boolean;
  /** The cell whose card is open. */
  cell: Picked | null;
}
export interface Picked {
  id: string;
  resolution: number;
  centre: LngLat;
}
export const hexStore = createStore<State>({ shown: null, loading: false, error: null, waiting: false, cell: null });
export const useHexes = <R>(select: (s: State) => R) => useStore(hexStore, select);

/** A pause after the last movement: steps of the wheel end one by one. */
const REST = 300;
export function useWindow(map: JafariMap | null): Window | null {
  const [at, setAt] = useState<Window | null>(null);
  useEffect(() => {
    if (!map) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      const v = windowOf(map);
      const next = v && snapped(v.bbox, map.camera().zoom);
      setAt((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    };
    const later = () => {
      clearTimeout(timer);
      timer = setTimeout(look, REST);
    };
    const off = [map.on('moveend', later), map.on('move', () => clearTimeout(timer))];
    const resized = new ResizeObserver(later);
    const el = document.getElementById('map');
    if (el) resized.observe(el);
    look();
    return () => {
      off.forEach((f) => f());
      clearTimeout(timer);
      resized.disconnect();
    };
  }, [map]);
  return map ? at : null;
}

/** Versions of all that the answer depends on: when one changes, the server is asked again. */
function useVersions(hexes: Hexes | null) {
  return useCatalog((s) =>
    (s.catalog?.layers ?? [])
      .filter((l) => hexes && ((ofObjects(hexes.measure) && l.id in hexes.layers) || (ofPeople(hexes.measure) && isPeople(l))))
      .map((l) => `${l.id} ${l.version} ${l.status}`)
      .join(),
  );
}

let again = () => {};
export const retryHexes = () => again();

/** Counts what is chosen in the window the map stands at. The request before is aborted, so a slow old answer never takes the place of a new one. */
export function useHexLoader(hexes: Hexes | null) {
  const map = useMap();
  const dataset = useDataset();
  const at = useWindow(hexes ? map : null);
  const words = useWords();
  const none = !hexes;
  useEffect(() => (none ? undefined : followCatalog()), [none]);
  // Without the versions the same would be asked twice: before the catalog is here and after.
  const known = useCatalog((s) => !!(s.catalog || s.error));
  const versions = useVersions(hexes);
  const [round, setRound] = useState(0);
  const enough = !!hexes && (!ofObjects(hexes.measure) || Object.keys(hexes.layers).length > 0);
  const request: HexRequest | null =
    enough && known && at && dataset ? { dataset: dataset.id, bbox: at.bbox, zoom: at.zoom + (hexes.look === 'heat' ? DEEPER : 0), measure: hexes.measure, layers: hexes.layers, words } : null;
  const key = request && JSON.stringify([request, versions, dataset!.version, hexes!.look]);

  useEffect(() => {
    if (!enough) hexStore.set({ shown: null, loading: false, error: null, waiting: false });
  }, [enough]);
  useEffect(() => {
    if (!request) return;
    const ctl = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let tries = 0;
    const { look, measure } = hexes!;
    const run = () => {
      hexStore.set({ loading: true });
      getHexes(request, ctl.signal).then(
        (data) => {
          if (ctl.signal.aborted) return;
          const old = hexStore.get().shown;
          if (old?.data !== data || old.look !== look || old.measure !== measure || old.at !== at) hexStore.set({ shown: { data, look, measure, at: at! } });
          hexStore.set({ loading: false, error: null, waiting: false });
          // It is a good answer, only not of all the countries: asking goes on, but seldom.
          if (data.partial) timer = setTimeout(run, (PAUSES[tries++] ?? 60) * 1000);
        },
        (e: unknown) => {
          if (ctl.signal.aborted || isAbort(e)) return;
          const error = e instanceof ApiError ? e : new ApiError('client', 0, String(e));
          // A refusal stays a refusal until something else is asked.
          const refused = error.status >= 400 && error.status < 500 && error.status !== 429;
          const pause = refused ? null : marksTry(error, tries++);
          // Numbers of another measure under the words of this one would be a lie.
          const old = hexStore.get().shown;
          hexStore.set({ loading: false, error, waiting: pause !== null, ...((refused || old?.measure !== measure) && { shown: null }) });
          if (pause !== null) timer = setTimeout(run, pause);
        },
      );
    };
    run();
    return () => {
      ctl.abort();
      clearTimeout(timer);
    };
  }, [key, round]);
  useEffect(() => {
    again = () => setRound((r) => r + 1);
    return () => {
      again = () => {};
      hexStore.set({ shown: null, loading: false, error: null, waiting: false, cell: null });
    };
  }, []);
}
