import { useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import type { ApiError } from '../../lib/api';
import type { CatalogLayer } from '../../lib/catalog';
import { refine, nav, useNav } from '../../lib/nav';
import { useTheme } from '../../lib/settings';
import { type Borders, choiceOf, colors, type Indicator, inLand, landOf, type Picked, picked, rank, type Statistics, type Territory } from '../../lib/statistics';
import { createStore, useStore } from '../../lib/store';
import { opacityOf, useOpacities } from '../layers/store';

interface State {
  /** The layer the data is of. */
  layer: string | null;
  data: Statistics | null;
  /** Countries whose regions have values, by the code. */
  lands: Territory[] | null;
  borders: Borders | null;
  error: ApiError | null;
  bordersError: ApiError | null;
  /** What failed is asked for again without a press. */
  waiting: boolean;
  bordersWaiting: boolean;
}
const NOTHING: State = { layer: null, data: null, lands: null, borders: null, error: null, bordersError: null, waiting: false, bordersWaiting: false };
/** Filled by the layer on the map, read by the sheet. */
export const statsStore = createStore<State>(NOTHING);
export const useStats = () => useStore(statsStore, (s) => s);
export const forget = () => statsStore.set({ ...NOTHING, lands: statsStore.get().lands });

let again = () => {};
export const setRetry = (f: () => void) => void (again = f);
export const retryStats = () => again();

/** What is chosen, counted once for the map, the legend and the list. */
export function useView(layer: CatalogLayer | undefined) {
  const { data } = useStats();
  const choice = useNav((n) => (layer ? n.layers[layer.id] : undefined));
  const theme = useTheme();
  const all = useOpacities();
  const opacity = layer ? opacityOf(layer, all) : 1;
  return useMemo(() => {
    const p = data && picked(data, choice);
    if (!data || !p) return null;
    const r = rank(data, p);
    return { ...p, ...r, colors: colors(r.classes.length, theme), opacity, data };
  }, [data, choice, theme, opacity]);
}
export type View = NonNullable<ReturnType<typeof useView>>;

export function pick(layer: CatalogLayer, p: Picked) {
  const { layers } = nav.get();
  refine({ layers: { ...layers, [layer.id]: inLand(choiceOf(p), landOf(layers[layer.id])) } });
}

export function useValue() {
  const t = useT();
  const lang = useLang();
  // 5,90 beside 5,24: as many digits everywhere.
  const number = (i: Indicator, v: number) => num(lang, v, i.decimals, i.decimals);
  return {
    number,
    unit: (i: Indicator) => unitName(i.unit, lang),
    full: (i: Indicator, v: number) => `${number(i, v)}\u00A0${unitName(i.unit, lang)}`,
    period: (i: Indicator, year: number) => t.stats.period[i.period](year),
  };
}
