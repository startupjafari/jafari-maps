import type { JafariMap, LngLat, Playback } from '@jafari/maps';
import { useMap } from '../../map/controller';
import type { Frames, FrameName } from './api';

/** What docs/MOON.md §5 adds to the map. A control stands only where its call is there: an engine without it shows no dead buttons. */
interface Additions {
  setPlanetLayer(id: string, layer: { url(frame: FrameName, z: number, x: number, y: number): string; frames: Frames; opacity?: number; order?: number } | null): void;
  setSunVector(v: { subsolar: LngLat; earth?: LngLat; time?: Date } | null): void;
  setReliefShadows(on: boolean): void;
  setBodyInSky(b: { id: string; subpoint: LngLat; angularSize: number; phase: number; distance?: number; picture?: string } | null): void;
  flight(path: readonly { position: LngLat; altitude: number }[]): Playback;
}
export type BodyMap = JafariMap & Partial<Additions>;
export const useBodyMap = () => useMap() as BodyMap | null;
/** The call, bound to its map, or `null`. */
export const able = <K extends keyof Additions>(map: BodyMap | null, k: K): Additions[K] | null => {
  const f = map?.[k] as Additions[K] | undefined;
  return typeof f === 'function' ? ((f as (...a: never[]) => unknown).bind(map) as Additions[K]) : null;
};
