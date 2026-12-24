import { type CatalogLayer, type ModelTime, timeFor } from '../../lib/catalog';
import { useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { useNow } from '../layers/Fresh';
import { isOn, useCatalog } from '../layers/store';

/** One time for all layers of the forecast: they are looked at together. Not in the address: tomorrow it would be of the past. */
const chosen = createStore<{ at: number | null }>({ at: null });
export const chooseTime = (at: number) => chosen.set({ at });

export function useForecastTime(l: CatalogLayer | undefined): ModelTime | null {
  const at = useStore(chosen, (s) => s.at);
  return timeFor(l?.raster?.times ?? [], at, useNow());
}

/** The layers of a model that are on, in the order of the catalogue. */
export function useForecasts(): CatalogLayer[] {
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const choices = useNav((n) => n.layers);
  return layers.filter((l) => !!l.raster?.times.length && isOn(l, choices));
}
