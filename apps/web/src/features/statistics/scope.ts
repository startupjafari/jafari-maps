import { useEffect, useRef } from 'react';
import { type CatalogLayer, isBase } from '../../lib/catalog';
import { type LayerChoice, nav, refine, useNav } from '../../lib/nav';
import { inLand, landOf } from '../../lib/statistics';
import { useStore } from '../../lib/store';
import { HOME, looksAt, useRegion, useWorld } from '../../lib/world';
import { cameraStore } from '../../map/controller';
import { useCatalog } from '../layers/store';
import { statsStore } from './store';

/** The country in the middle of the map, see `looksAt`. */
export function useLooksAt(): string | null {
  const region = useRegion();
  const info = useWorld();
  return useStore(cameraStore, (c) => looksAt(c.zoom, region, info));
}

export const statLayers = (all: readonly CatalogLayer[]) => all.filter((l) => l.statistics && !l.closed && l.status !== 'empty');

/** The layer that says most of a country, or of all of them: `''`. */
export function layerFor(all: readonly CatalogLayer[], land: string, lands: readonly { code: string }[] | null): CatalogLayer | undefined {
  const ofWorld = all.find((l) => l.countries);
  if (!land) return ofWorld;
  const own = land === HOME ? all.find((l) => !l.countries && !l.regions) : undefined;
  // Not known yet whether it has regions: the answer will say.
  const regions = !lands || lands.some((l) => l.code === land) ? all.find((l) => l.regions) : undefined;
  return own ?? regions ?? ofWorld;
}

const withLand = (to: CatalogLayer, choice: LayerChoice, land: string): LayerChoice => {
  if (choice === false) return withLand(to, true, land);
  const parts = inLand(choice, to.regions && land ? land : null);
  return parts.length ? parts : true;
};

/** One layer of values instead of another; the indicator and the year stay where the other has them too. */
export function swap(from: CatalogLayer | undefined, to: CatalogLayer, land = '') {
  const { layers } = nav.get();
  const { [from?.id ?? '']: choice = true, ...rest } = layers;
  refine({ layers: { ...rest, [to.id]: withLand(to, choice, land) }, area: null });
}

/** From afar the values of countries, nearer those of the regions of the country in view: the layer follows where the map goes. What was
 *  chosen by hand stays until the map comes to another place. */
export function useScope(on: CatalogLayer | undefined) {
  const land = useLooksAt();
  const area = useNav((n) => (n.panel === 'stats' ? n.area : null));
  const choice = useNav((n) => (on ? n.layers[on.id] : undefined));
  const all = useCatalog((s) => s.catalog?.layers);
  const lands = useStore(statsStore, (s) => s.lands);
  const last = useRef<string | null>(null);
  useEffect(() => {
    // The card of a territory is being read.
    if (land === null || area) return;
    const before = last.current;
    // Switched on in the list of layers, or a link to a country without regions.
    const chosen = landOf(choice);
    const lost = !!on?.regions && (!chosen || (!!lands && !lands.some((l) => l.code === chosen)));
    if (before === land && !lost) return;
    const layers = statLayers(all ?? []).filter((l) => !isBase(l));
    // Which countries have regions is not known yet.
    if (land && !lands && layers.some((l) => l.regions)) return;
    last.current = land;
    if (!on) return;
    if (lost && lands?.length) return swap(on, on, [land, HOME, lands[0]!.code].find((c) => lands.some((l) => l.code === c))!);
    if (before === null) return;
    const to = layerFor(layers, land, lands);
    if (to && (to.id !== on.id || (to.regions && landOf(choice) !== land))) swap(on, to, land);
  }, [land, area, on?.id, all, lands, choice]);
}
