import { useEffect, useRef } from 'react';
import { type CatalogLayer, isBase } from '../../lib/catalog';
import { nav, refine, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { looksHome, useRegion, useWorld } from '../../lib/world';
import { cameraStore } from '../../map/controller';
import { useCatalog } from '../layers/store';

export function useLooksHome(): boolean | null {
  const region = useRegion();
  const info = useWorld();
  return useStore(cameraStore, (c) => looksHome(c.zoom, region, info));
}

export const statLayers = (all: readonly CatalogLayer[]) => all.filter((l) => l.statistics && !l.closed && l.status !== 'empty');

/** One layer of values instead of another; the indicator and the year stay where the other has them too. */
export function swap(from: CatalogLayer | undefined, to: CatalogLayer) {
  const { layers } = nav.get();
  const { [from?.id ?? '']: choice = true, ...rest } = layers;
  refine({ layers: { ...rest, [to.id]: choice === false ? true : choice }, area: null });
}

/** Kazakhstan has its own statistics, the rest of the world those of countries: the layer follows where the map goes. What was chosen
 *  by hand stays until the map comes to another place. */
export function useScope(on: CatalogLayer | undefined) {
  const home = useLooksHome();
  const area = useNav((n) => (n.panel === 'stats' ? n.area : null));
  const all = useCatalog((s) => s.catalog?.layers);
  const last = useRef<boolean | null>(null);
  useEffect(() => {
    // The card of a territory is being read.
    if (home === null || area) return;
    const before = last.current;
    last.current = home;
    if (before === null || before === home || !on || on.countries !== home) return;
    const other = statLayers(all ?? []).find((l) => !isBase(l) && l.countries !== home);
    if (other) swap(on, other);
  }, [home, area, on?.id, all]);
}
