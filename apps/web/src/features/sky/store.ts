import type { LngLat } from '@jafari/maps';
import type { ApiError } from '../../lib/api';
import { type Aircraft, SAT_KINDS, type SatKind, type Satellites, type Sight } from '../../lib/flyers';
import type { Sea, Ship } from '../../lib/ships';
import { createStore, useStore } from '../../lib/store';

interface Sky {
  satellites: Satellites | null;
  noSatellites: ApiError | null;
  /** Kinds taken off the map. */
  hidden: readonly SatKind[];
  /** Whose satellites stand out, by the code of the catalogue. */
  country: string;
  sight: Sight | null;
  noAircraft: ApiError | null;
  /** So much is in view that what moves is that of the whole world. */
  far: boolean;
  /** Heard lately, by the address: a card stays readable when the map has moved on. */
  known: ReadonlyMap<string, Aircraft>;
  sea: Sea | null;
  noShips: ApiError | null;
  /** The same for ships, by the MMSI. */
  knownShips: ReadonlyMap<string, Ship>;
}
export const sky = createStore<Sky>({ satellites: null, noSatellites: null, hidden: [], country: 'KAZ', sight: null, noAircraft: null, far: false, known: new Map(), sea: null, noShips: null, knownShips: new Map() });
export const useSky = <R,>(select: (s: Sky) => R) => useStore(sky, select);

/** From all of them a press leaves only that kind; further ones are added and taken away. Without any it is all of them again. */
export function kindsAfter(hidden: readonly SatKind[], k: SatKind): SatKind[] {
  if (!hidden.length) return SAT_KINDS.filter((x) => x !== k);
  const next = hidden.includes(k) ? hidden.filter((x) => x !== k) : [...hidden, k];
  return next.length === SAT_KINDS.length ? [] : next;
}
export const toggleKind = (k: SatKind) => sky.set({ hidden: kindsAfter(sky.get().hidden, k) });

/** The place whose card a satellite was opened from. */
export const chosen: { now: { id: number; at: LngLat; name: string } | null } = { now: null };

/** The one that was pressed on the map is in view: its card does not move the map. */
export const pressed = { id: '' };

/** On the plate and on the map alike; bright enough for a dark map, and the engine edges them for a light one. */
export const SAT_COLORS: Record<SatKind, string> = { station: '#ffffff', national: '#22d3ee', navigation: '#4ade80', weather: '#fb923c', internet: '#7c9cff', other: '#c4b5fd' };
export const AIRCRAFT_COLORS = { air: '#fcc419', ground: '#a8b3c2', alarm: '#ff5d5d' };
export const SHIP_COLORS = { moves: '#2ee6b6', stands: '#8fb8c4' };
