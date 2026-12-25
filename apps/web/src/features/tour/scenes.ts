import type { Camera, LngLat, Shot } from '@jafari/maps';
import { newId } from '../../lib/id';
import { isLngLat, isObject } from '../../lib/storage';

/** A place of a show and how long it is looked at. */
export interface Scene extends Camera {
  id: string;
  name: string;
  /** It was seen on the globe. */
  globe: boolean;
  /** Seconds of the way here; `null`: as long as the way needs. */
  way: number | null;
  /** Seconds to stay; with an orbit, of the orbit, and 0 is its usual pace. */
  hold: number;
  /** Degrees to turn around the place. */
  orbit: number;
  /** Where the Sun stands, milliseconds; `null`: as it was. */
  sun: number | null;
}
export const MOST = 50;
export const WAY = 20;
export const HOLD = 30;
const NAME = 80;

const number = (v: unknown, low: number, high: number, or: number) => (typeof v === 'number' && Number.isFinite(v) ? Math.min(high, Math.max(low, v)) : or);

/** What is kept in the browser may be edited by hand or come from another version. */
export function readScene(v: unknown): Scene | null {
  if (!isObject(v) || !isLngLat(v.center) || typeof v.zoom !== 'number' || !Number.isFinite(v.zoom)) return null;
  return {
    id: typeof v.id === 'string' && v.id ? v.id.slice(0, 64) : newId(),
    name: typeof v.name === 'string' ? v.name.slice(0, NAME) : '',
    center: [v.center[0], v.center[1]],
    zoom: number(v.zoom, 0, 22, 0),
    bearing: ((number(v.bearing, -3600, 3600, 0) % 360) + 360) % 360,
    pitch: number(v.pitch, 0, 70, 0),
    globe: v.globe === true,
    way: v.way === null || v.way === undefined ? null : number(v.way, 1, WAY, 5),
    hold: number(v.hold, 0, HOLD, 3),
    orbit: number(v.orbit, 0, 360, 0),
    sun: typeof v.sun === 'number' && v.sun >= Date.UTC(1900, 0) && v.sun < Date.UTC(2100, 0) ? v.sun : null,
  };
}
/** With new ids where two are the same. */
export function readScenes(v: unknown): Scene[] {
  const ids = new Set<string>();
  return (Array.isArray(v) ? v : [])
    .slice(0, MOST)
    .map(readScene)
    .filter((s) => s !== null)
    .map((s) => {
      const own = ids.has(s.id) ? { ...s, id: newId() } : s;
      ids.add(own.id);
      return own;
    });
}

export const shotOf = (s: Scene): Shot => ({
  center: s.center,
  zoom: s.zoom,
  bearing: s.bearing,
  pitch: s.pitch,
  ...(s.way !== null && { ms: s.way * 1000 }),
  ...((s.hold > 0 || !s.orbit) && { hold: s.hold * 1000 }),
  ...(s.orbit > 0 && { orbit: s.orbit }),
  ...(s.sun !== null && { sun: new Date(s.sun) }),
});

const scene = (name: string, center: LngLat, more: Partial<Scene>): Scene => ({ id: newId(), name, center, zoom: 13, bearing: 0, pitch: 0, globe: false, way: null, hold: 0, orbit: 0, sun: null, ...more });

/** Down from space to what is on the map now, and around it. */
export function fromSpace(name: string, at: Camera): Scene[] {
  const near = Math.max(at.zoom, 12);
  // Aside of the place, so that the flight is seen to go somewhere.
  const away: LngLat = [((at.center[0] - 40 + 540) % 360) - 180, Math.max(-50, Math.min(50, at.center[1] - 15))];
  return [scene(name, away, { zoom: 2, globe: true, way: 2, hold: 1 }), scene(name, at.center, { zoom: near, bearing: at.bearing, pitch: Math.max(at.pitch, 50), globe: true, orbit: 90, hold: 8 })];
}
export const aroundHere = (name: string, at: Camera): Scene[] => [scene(name, at.center, { zoom: at.zoom, bearing: at.bearing, pitch: Math.max(at.pitch, 55), orbit: 360, hold: 30, way: 1 })];
/** Any places with names, one after another. */
export const placeByPlace = (places: readonly { name: string; position: LngLat }[], zoom: number): Scene[] => places.slice(0, MOST).map((p, i) => scene(p.name, p.position, { zoom, pitch: 50, bearing: (i * 40) % 360, orbit: 30, hold: 5 }));
