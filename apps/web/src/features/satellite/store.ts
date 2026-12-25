import type { LngLat } from '@jafari/maps';
import { useEffect, useState } from 'react';
import { type CatalogLayer, getDates, type PictureDay, type PictureVersion } from '../../lib/catalog';
import { useLoad } from '../../lib/data';
import { type Half, nav, refine, useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { freeCentre, useMap } from '../../map/controller';
import { isOn, showOnly, useCatalog } from '../layers/store';
import { covers, dateOf, dayOf, earliest, isPicture, type OfHalf, onDate, type Pair, pairOf } from './days';

/** Chosen days by layer. Not in the address: another server keeps other days under these numbers. While two pictures are compared, the days of
 *  both are in the address instead, as dates. */
const chosen = createStore<{ days: Readonly<Record<string, string>> }>({ days: {} });
const keepDay = (layer: string, version: string) => chosen.set({ days: { ...chosen.get().days, [layer]: version } });
export function chooseDay(l: CatalogLayer, version: string) {
  const { compare, halves } = nav.get();
  const v = l.raster?.versions.find((x) => x.version === version);
  if (compare !== null && halves?.[1].layer === l.id && v) refine({ halves: [halves[0], { layer: l.id, day: dateOf(v) }] });
  else keepDay(l.id, version);
}
export function useDay(l: CatalogLayer): PictureVersion | null {
  const version = useStore(chosen, (s) => s.days[l.id]);
  const compared = useNav((n) => (n.compare !== null && n.halves?.[1].layer === l.id ? n.halves[1].day : undefined));
  return onDate(l.raster, compared) ?? dayOf(l.raster, version);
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
export function useDays(l: CatalogLayer | null, at: LngLat) {
  const r = l?.raster;
  const asks = r?.places && covers(r, at);
  return useLoad<PictureDay[]>(asks ? `days ${l!.id} ${l!.version} ${r.versions.length} ${at}` : null, (s) => getDates(l!.source?.id ?? l!.id, at, s));
}


// ------------------------------------------------------- before and after --

const halfOf = ({ layer, day }: OfHalf): Half => ({ layer: layer.id, day: dateOf(day) });

export function usePair(): Pair | null {
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const on = usePictures();
  const { compare, halves } = useNav((n) => n);
  const version = useStore(chosen, (s) => s.days);
  const l = on.find((x) => x.id === halves?.[1].layer) ?? on.at(-1);
  const day = l && ((l.id === halves?.[1].layer ? onDate(l.raster, halves[1].day) : null) ?? dayOf(l.raster, version[l.id]));
  return pairOf(layers, l && day ? { layer: l, day } : null, compare, halves);
}

export const setPair = ({ at, left, right }: Pair) => refine({ compare: at, halves: [halfOf(left), halfOf(right)] });
/** Another picture on the left. */
export const setLeft = (pair: Pair, left: OfHalf) => setPair({ ...pair, left });

/** The left picture is the earliest of the place by the same source, or that of another source if there is no other day. `here`: the days
 *  of the place, newest first. */
export function startCompare(all: readonly CatalogLayer[], right: OfHalf, here: readonly PictureDay[] = []) {
  const { layer } = right;
  const versions = layer.raster!.versions;
  const of = (d: PictureDay | undefined) => versions.find((v) => v.version === d?.version);
  const first = of(here.at(-1)) ?? earliest(layer);
  const last = of(here[0]) ?? versions.reduce((a, b) => (b.at > a.at ? b : a));
  // What is seen now is itself the earliest: the newest goes to the right.
  const day = first && right.day.at <= first.at ? last : right.day;
  if (first && first.version !== day.version) return setPair({ at: 0.5, left: { layer, day: first }, right: { layer, day } });
  const other = all.find((l) => l.id !== layer.id && l.raster?.versions.length);
  if (other) setPair({ at: 0.5, left: { layer: other, day: dayOf(other.raster, undefined)! }, right });
}
export const canCompare = (all: readonly CatalogLayer[], l: CatalogLayer) => l.raster!.versions.length > 1 || all.some((x) => x.id !== l.id && x.raster?.versions.length);

export function swapPair(all: readonly CatalogLayer[], pair: Pair) {
  // The layer first: the right half is always a picture that is on.
  if (pair.left.layer.id !== pair.right.layer.id) showOnly(all, pair.left.layer);
  setPair({ at: pair.at, left: pair.right, right: pair.left });
}
/** The right picture stays, of the same day. */
export function endCompare(pair: Pair | null) {
  if (pair) keepDay(pair.right.layer.id, pair.right.day.version);
  refine({ compare: null, halves: null });
}
