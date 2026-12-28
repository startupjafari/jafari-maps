import type { Camera, DatasetInfo, LngLat } from '@jafari/maps';
import { createContext, type ReactNode, useContext, useMemo } from 'react';
import { useLang } from '../../i18n';
import { planetDict } from '../../i18n/planet';
import { type Loaded, useLoad } from '../../lib/data';
import { useNav } from '../../lib/nav';
import { covering, mapState } from '../../map/controller';
import { type BodyInfo, type BodyLayer, type Ephemeris, getEphemeris } from './api';
import { placeAt } from './ephemeris';
import { metresPerPixel, towards, zoomFor } from './geo';

export interface Body extends BodyInfo {
  id: string;
  radius: number;
  dataset: DatasetInfo;
  sky: Loaded<Ephemeris>;
}
const Context = createContext<Body | null>(null);
export const useBody = () => useContext(Context)!;
export const useWords = () => planetDict[useLang()];

export function BodyProvider({ id, info, dataset, children }: { id: string; info: BodyInfo; dataset: DatasetInfo; children: ReactNode }) {
  const sky = useLoad(info.ephemeris ? `${id} ${dataset.version}` : null, (s) => getEphemeris(id, s));
  const { data, error, loading } = sky;
  const value = useMemo((): Body => ({ ...info, id, radius: info.body.radius, dataset, sky }), [id, info, dataset, data, error, loading]);
  return <Context value={value}>{children}</Context>;
}

/* ---------------------------------------------------------------- layers */

export interface Shown {
  layer: BodyLayer;
  /** 0…1. */
  opacity: number;
}
export const opacityOf = (l: BodyLayer, chosen: Readonly<Record<string, number | null>>) => (chosen[l.id] ?? Math.round((l.default_opacity ?? 1) * 100)) / 100;
/** The one below all others: that of the address, otherwise the first of the catalogue. */
export const baseOf = (layers: readonly BodyLayer[], chosen: Readonly<Record<string, number | null>>) => layers.find((l) => l.base && l.id in chosen) ?? layers.find((l) => l.base) ?? null;
/** From the lowest up. */
export function shownLayers(layers: readonly BodyLayer[], chosen: Readonly<Record<string, number | null>>): Shown[] {
  const base = baseOf(layers, chosen);
  const over = Object.keys(chosen).flatMap((id) => layers.find((l) => l.id === id && !l.base) ?? []);
  return [...(base ? [base] : []), ...over].map((layer) => ({ layer, opacity: opacityOf(layer, chosen) }));
}
export function useShown(): Shown[] {
  const { layers } = useBody();
  const chosen = useNav((n) => n.bodyLayers);
  return useMemo(() => shownLayers(layers, chosen), [layers, chosen]);
}
/** Colours that stand for numbers or kinds: the night must not repaint them. */
export const isData = (l: BodyLayer) => !!l.legend;

/* ------------------------------------------------------------------- sky */

export interface Sky {
  at: number;
  /** `null`: the tables do not reach this moment. */
  sun: LngLat | null;
  earth: { position: LngLat; km: number | null } | null;
}
export function skyOf(e: Ephemeris | undefined, at: number): Sky {
  return { at, sun: (e?.sun && placeAt(e.sun, at)?.position) || null, earth: (e?.earth && placeAt(e.earth, at)) || null };
}

/* ---------------------------------------------------------------- camera */

/** Flies so that the place stands in the middle of what the sheet leaves free. */
export function goTo(p: LngLat, zoom: number, radius: number, more: Partial<Camera> = {}) {
  const { map } = mapState.get();
  if (!map) return;
  map.flyTo({ ...more, center: centreFor(p, zoom, radius, more.bearing ?? map.camera().bearing), zoom });
}
/** What was chosen in the search. The sheet that opens for it moves the map: only then it is known how large the thing is and what the sheet covers. */
let sought: LngLat | null = null;
export const seek = (p: LngLat) => void (sought = p);
/** Goes there after the sheet has taken its place; `false`: nobody has asked for it. */
export function arrive(p: LngLat, zoom: number, radius: number): boolean {
  const asked = sought !== null && Math.abs(sought[0] - p[0]) < 1e-3 && Math.abs(sought[1] - p[1]) < 1e-3;
  sought = null;
  if (asked) requestAnimationFrame(() => goTo(p, zoom, radius));
  return asked;
}
function centreFor(p: LngLat, zoom: number, radius: number, bearing: number): LngLat {
  const [dx, dy] = covering();
  const px = Math.hypot(dx, dy);
  // From afar the globe is seen whole, and a shift of its middle would turn it instead of moving it.
  if (!px || zoom < 4) return p;
  return towards(p, bearing + (Math.atan2(-dx, dy) * 180) / Math.PI, px * metresPerPixel(p[1], zoom, radius), radius);
}
/** So close that something of this size takes a good part of the window. */
export function zoomOn(p: LngLat, metres: number | null, radius: number): number {
  const box = document.getElementById('map')?.getBoundingClientRect();
  const side = Math.min(box?.width ?? 600, box?.height ?? 600);
  return Math.max(1.5, Math.min(14, metres ? zoomFor(metres, side * 0.42, p[1], radius) : 9));
}
/** The whole body, for the first look and for its far side. */
export function whole(center: LngLat, side: number): Camera {
  return { center, zoom: Math.max(0, 2.51 + Math.log2(Math.max(side, 1) / 959)), bearing: 0, pitch: 0 };
}
