import type { DatasetInfo, LngLat, Playback } from '@jafari/maps';
import { bodyOf, datasets } from '../../lib/data';
import { go, nav, refine } from '../../lib/nav';
import { cameraStore, mapArea, mapState } from '../../map/controller';
import { type BodyInfo, type Ephemeris, type Measured, measure } from './api';
import { goTo, skyOf, whole, zoomOn } from './body';
import { distance, skyAt, towards } from './geo';
import { type Look, lookNow, looksOf, putLook, roomFor } from './looks';
import { chosen } from './missions';
import { momentNow } from './moment';
import { type Kind, LEAST, MOST_POINTS, ruler } from './ruler';
import { able, type BodyMap } from './sdk';
import { LANDINGS, orbitKey, putAway, putOn, TRACKS, turn } from './store';
import { bodyInfo, bodySky } from './world';

/* What can be done on the map of a body, for those who are not its sheets: Jafari Nano calls it by words.
 * Nothing here opens or closes a panel but `openObject`. */

export interface BodyNow {
  id: string;
  radius: number;
  dataset: DatasetInfo;
  info: BodyInfo;
  /** `undefined`: the set has no tables, or they could not be read. */
  sky: Ephemeris | undefined;
}
/** `null`: on the Earth, or this body is not installed. */
export async function bodyNow(): Promise<BodyNow | null> {
  const id = nav.get().body;
  const dataset = datasets.get().bodies.find((d) => bodyOf(d) === id);
  if (!id || !dataset) return null;
  const info = await bodyInfo(id, dataset.version);
  const sky = info.ephemeris ? await bodySky(id, dataset.version).catch(() => undefined) : undefined;
  // One may have left while it was loading.
  return nav.get().body === id ? { id, radius: info.body.radius, dataset, info, sky } : null;
}
const bodyMap = () => mapState.get().map as BodyMap | null;

/* ---------------------------------------------------------------- places */

/** So close that something of this size is seen whole. */
export async function showPlace(at: LngLat, metres?: number | null): Promise<void> {
  const now = await bodyNow();
  if (now) goTo(at, zoomOn(metres ?? null, now.radius), now.radius);
}
export const openObject = (id: string) => go({ panel: 'object', object: id, q: '' });

export type Side = 'near' | 'far' | 'north' | 'south';
const SIDES: Record<Side, LngLat> = { near: [0, 0], far: [180, 0], north: [0, 90], south: [0, -90] };
/** The side that faces the Earth, the other one, or a pole. */
export function showSide(side: Side): boolean {
  const map = nav.get().body ? bodyMap() : null;
  if (!map) return false;
  const { width, height } = mapArea();
  const all = whole(SIDES[side], Math.min(width, height));
  map.flyTo({ ...all, zoom: all.zoom + (side === 'north' || side === 'south' ? 2 : 0) });
  return true;
}

/* -------------------------------------------------------- light and looks */

/** The moment of the Sun, the Earth and the craft; `null`: now. */
export const setMoment = (ms: number | null) => refine({ time: ms === null ? null : Math.round(ms / 60_000) * 60_000 });
/** That of the Sun, or even light everywhere. */
export const setLight = (sun: boolean) => refine({ even: !sun });
/** A plane instead of the globe. */
export const setFlat = (flat: boolean) => refine({ flat });
/** 1: as it is; the engine keeps it until the page is loaded anew. */
export const setHeights = (times: number) => bodyMap()?.setRelief({ exaggeration: Math.min(3, Math.max(1, times)) });

export async function looks(): Promise<{ all: Look[]; now: Look | undefined }> {
  const now = await bodyNow();
  const all = now ? looksOf(now.info.layers) : [];
  return { all, now: lookNow(all, nav.get().bodyLayers) };
}
export async function setLook(id: string): Promise<boolean> {
  const layers = (await bodyNow())?.info.layers ?? [];
  const look = looksOf(layers).find((l) => l.id === id);
  return !!look && putLook(look, layers);
}

/* ---------------------------------------------------------------- layers */

/** `false`: there is no such layer, or as many as can be shown are on. */
export async function putLayer(id: string): Promise<boolean> {
  const layers = (await bodyNow())?.info.layers ?? [];
  const layer = layers.find((l) => l.id === id && !l.base);
  if (!layer || !roomFor(id, layers, nav.get().bodyLayers)) return false;
  if (!(id in nav.get().bodyLayers)) putOn(layer);
  return true;
}
export const takeLayer = (id: string) => putAway(id);
/** Every layer and what is shown of the missions; the picture of the ground stays. */
export async function clearLayers(): Promise<void> {
  const layers = (await bodyNow())?.info.layers ?? [];
  turn(Object.keys(nav.get().bodyLayers).filter((id) => !layers.some((l) => l.base && l.id === id)), false);
}

/* -------------------------------------------------------------- missions */

/** What is not named stays as it is. */
export async function showMissions(what: { landings?: boolean; tracks?: boolean; orbits?: boolean }): Promise<void> {
  if (what.landings !== undefined) turn([LANDINGS], what.landings);
  if (what.tracks !== undefined) turn([TRACKS], what.tracks);
  if (what.orbits !== undefined) turn(((await bodyNow())?.sky?.orbits ?? []).map((o) => orbitKey(o.id)), what.orbits);
}
/** The landing or the way that stands out on the map, by its id in `getMissions`. */
export const chooseMission = (id: string | null) => chosen.set({ id });

/* --------------------------------------------------------------- measure */

/** Draws the figure on the map and answers with its numbers; `null`: too few points or too many. */
export async function measureShape<K extends Kind>(kind: K, points: LngLat[]): Promise<Measured[K] | null> {
  const now = await bodyNow();
  if (!now || points.length < LEAST[kind] || points.length > MOST_POINTS || (kind === 'crater' && points.length !== 2)) return null;
  ruler.set({ kind, points });
  return measure(now.id, kind, points);
}
export const clearMeasure = () => ruler.set({ points: [] });

/* --------------------------------------------------------------- flights */

/** Comes down to the place in one long move and goes once around it. */
export function circle(at: LngLat, zoom: number): Playback | null {
  const map = bodyMap();
  return map?.play([{ center: at, zoom, pitch: 60, bearing: map.camera().bearing }, { orbit: 360, hold: 24_000 }]) ?? null;
}

/** How far a flight goes and how high over the ground, metres. */
const [FAR, HIGH, STEPS] = [400_000, 12_000, 40];
/** Over the surface, the way the map looks now; `null`: the engine cannot. */
export async function flyOver(at?: LngLat): Promise<Playback | null> {
  const now = await bodyNow();
  const flight = able(bodyMap(), 'flight');
  if (!now || !flight) return null;
  const { center, bearing } = cameraStore.get();
  return flight(Array.from({ length: STEPS + 1 }, (_, i) => ({ position: towards(at ?? center, bearing, (FAR * i) / STEPS, now.radius), altitude: HIGH })));
}

/** The window reaches about 13° over the horizon, and its upper edge is under the islands: higher than this the Earth is not in it, degrees. */
const TOP = 9;
/** Where it stands well over the mountains and is seen whole. */
const LOW = 6;
/** The nearest place where the Earth is so low: straight away from the point that has it overhead. */
function lower(at: LngLat, under: LngLat, far: number): LngLat {
  const { azimuth } = skyAt(at, under, far);
  let [a, b] = [0, Math.PI];
  for (let i = 0; i < 40; i++) {
    const m = (a + b) / 2;
    if (skyAt(towards(at, azimuth + 180, m, 1), under, far).elevation > LOW) a = m;
    else b = m;
  }
  return towards(at, azimuth + 180, a, 1);
}
/** From the ground, towards the Earth. From under it one goes to where it is low: `moved_m` tells how far. */
export async function lookAtEarth(at: LngLat): Promise<{ ok: true; from: LngLat; moved_m: number } | { ok: false; why: 'never_rises' | 'no_table' | 'no_engine' }> {
  const now = await bodyNow();
  const map = bodyMap();
  if (!now || !map || !able(map, 'setBodyInSky')) return { ok: false, why: 'no_engine' };
  const { earth } = skyOf(now.sky, momentNow());
  if (!earth?.km) return { ok: false, why: 'no_table' };
  const far = (earth.km * 1000) / now.radius;
  const { elevation } = skyAt(at, earth.position, far);
  if (elevation <= 0) return { ok: false, why: 'never_rises' };
  const from = elevation > TOP ? lower(at, earth.position, far) : at;
  map.flyTo({ center: from, zoom: 14, pitch: 85, bearing: skyAt(from, earth.position, far).azimuth });
  return { ok: true, from, moved_m: from === at ? 0 : distance(at, from, now.radius) };
}
