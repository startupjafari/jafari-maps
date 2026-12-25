import type { LngLat } from '@jafari/maps';
import { useEffect, useState } from 'react';
import { type CatalogLayer, getDates, type PictureDay, type PictureVersion } from '../../lib/catalog';
import { useLoad } from '../../lib/data';
import { useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { freeCentre, useMap } from '../../map/controller';
import { isOn, useCatalog } from '../layers/store';
import { covers, dayOf, isPicture, type Shown, shownAt } from './days';

/** Chosen days by layer. Not in the address: another server keeps other days under these numbers. */
const chosen = createStore<{ days: Readonly<Record<string, string>> }>({ days: {} });
export const chooseDay = (layer: string, version: string) => chosen.set({ days: { ...chosen.get().days, [layer]: version } });
export function useDay(l: CatalogLayer): PictureVersion | null {
  const version = useStore(chosen, (s) => s.days[l.id]);
  return dayOf(l.raster, version);
}

/** The pictures that are on, in the order of the catalogue. */
export function usePictures(): CatalogLayer[] {
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const choices = useNav((n) => n.layers);
  return layers.filter((l) => isPicture(l) && isOn(l, choices));
}

const near = (p: LngLat): LngLat => [+p[0].toFixed(3), +p[1].toFixed(3)];
/** The middle of what is seen of the map, once it has stopped. */
export function useCentre(): LngLat {
  const map = useMap();
  const [at, setAt] = useState(() => near(freeCentre()));
  useEffect(() => {
    if (!map) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        const p = near(freeCentre());
        setAt((old) => (old[0] === p[0] && old[1] === p[1] ? old : p));
      }, 250);
    };
    look();
    const off = map.on('moveend', look);
    return () => {
      clearTimeout(timer);
      off();
    };
  }, [map]);
  return at;
}

/** Days of the place; for a source whose pictures all have one date, of the source. */
export function useDays(l: CatalogLayer, at: LngLat) {
  const r = l.raster!;
  const asks = r.places && covers(r, at);
  return useLoad<PictureDay[]>(asks ? `days ${l.id} ${l.version} ${r.versions.length} ${at}` : null, (s) => getDates(l.source?.id ?? l.id, at, s));
}

export type Seen = Shown | { is: 'loading' } | { is: 'failed' } | { is: 'outside' } | { is: 'whole'; at: number };
/** Of what day the picture in the middle of the map really is. */
export function seenAt(l: CatalogLayer, day: PictureVersion | null, at: LngLat, { data, error }: { data?: PictureDay[]; error: unknown }): Seen | null {
  const r = l.raster!;
  if (!day) return null;
  if (!covers(r, at)) return { is: 'outside' };
  if (!r.places) return { is: 'whole', at: day.at };
  if (error) return { is: 'failed' };
  return data ? shownAt(data, day.at) : { is: 'loading' };
}
