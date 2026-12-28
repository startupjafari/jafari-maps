import type { AircraftFix, LngLat, SatelliteOrbit } from '@jafari/maps';
import { api } from './api';
import { type LayerSource, readSource } from './catalog';
import { timeOf } from './freshness';
import { isObject } from './storage';

/** What flies: `/api/v1/live`, docs/API.md. */
export const SAT_KINDS = ['station', 'national', 'navigation', 'weather', 'internet', 'other'] as const;
export type SatKind = (typeof SAT_KINDS)[number];
export interface Satellite {
  id: number;
  name: string;
  kind: SatKind;
  /** Code of the owner in the catalogue; empty: it does not tell. */
  owner: string;
  orbit: Omit<SatelliteOrbit, 'color' | 'large'>;
}
export interface Satellites {
  fetched: number | null;
  source: LayerSource | null;
  all: readonly Satellite[];
  byId: ReadonlyMap<number, Satellite>;
}
export interface SatelliteFacts {
  designator: string;
  epoch: number | null;
  period: number | null;
  inclination: number | null;
  status: string | null;
  owner: string | null;
  launched: string | null;
  site: string | null;
  apogee: number | null;
  perigee: number | null;
}
export interface Aircraft {
  id: string;
  key: number;
  /** Seconds since 1970. */
  time: number;
  position: LngLat;
  altitude: number | null;
  ground: boolean;
  speed: number | null;
  course: number | null;
  climb: number | null;
  flight: string | null;
  registration: string | null;
  model: string | null;
  description: string | null;
  operator: string | null;
  squawk: string | null;
  outside: number | null;
  military: boolean;
}
export interface Sight {
  aircraft: readonly Aircraft[];
  cells: number;
  unknown: number;
  /** Seconds until asking again may bring something. */
  next: number;
  spent: boolean;
  source: LayerSource | null;
}

export const number = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
export const text = (v: unknown) => (typeof v === 'string' && v.trim() ? v.trim() : null);
export const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);

export function readSatellites(v: unknown): Satellites {
  const o = isObject(v) ? v : {};
  const [kinds, names, kind, owners, owner] = [list(o.kinds), list(o.names), list(o.kind), list(o.owners), list(o.owner)];
  const all = list(o.orbits).flatMap((row, i): Satellite[] => {
    const n = list(row).map(Number);
    if (n.length < 9 || !n.every(Number.isFinite)) return [];
    const [key, epoch, motion, eccentricity, inclination, node, perigee, anomaly, drag] = n as [number, number, number, number, number, number, number, number, number];
    return [{ id: key, name: text(names[i]) ?? String(key), kind: SAT_KINDS.find((k) => k === kinds[Number(kind[i])]) ?? 'other', owner: text(owners[Number(owner[i])]) ?? '', orbit: { key, epoch, motion, eccentricity, inclination, node, perigee, anomaly, drag } }];
  });
  return { fetched: timeOf(o.fetched), source: readSource(o.source), all, byId: new Map(all.map((s) => [s.id, s])) };
}

/** Those of the country are of one kind, whatever they do; a station stays a station. */
export const kindFor = (s: Pick<Satellite, 'kind' | 'owner'>, country: string): SatKind => (s.kind !== 'station' && s.owner === country ? 'national' : s.kind);

export function readFacts(v: unknown): SatelliteFacts {
  const o = isObject(v) ? v : {};
  return {
    designator: text(o.designator) ?? '', epoch: timeOf(o.epoch), period: number(o.period), inclination: number(o.inclination), status: text(o.status), owner: text(o.owner),
    launched: text(o.launched), site: text(o.site), apogee: number(o.apogee), perigee: number(o.perigee_height),
  };
}

export function readSight(v: unknown): Sight {
  const o = isObject(v) ? v : {};
  const aircraft = list(o.aircraft).flatMap((a): Aircraft[] => {
    if (!isObject(a)) return [];
    const [id, key, time, lon, lat] = [text(a.id), number(a.key), number(a.time), number(a.lon), number(a.lat)];
    if (!id || key === null || time === null || lon === null || lat === null) return [];
    return [{
      id, key, time, position: [lon, lat], altitude: number(a.altitude), ground: a.ground === true, speed: number(a.speed), course: number(a.course), climb: number(a.climb), flight: text(a.flight),
      registration: text(a.registration), model: text(a.model), description: text(a.description), operator: text(a.operator), squawk: text(a.squawk), outside: number(a.outside), military: a.military === true,
    }];
  });
  return { aircraft, cells: number(o.cells) ?? 0, unknown: number(o.unknown) ?? 0, next: Math.max(2, number(o.next) ?? 60), spent: o.spent === true, source: readSource(o.source) };
}

export const getSatellites = (signal?: AbortSignal) => api<unknown>('/live/satellites', { signal }).then(readSatellites);
export const getSatellite = (id: string, signal?: AbortSignal) => api<unknown>(`/live/satellites/${encodeURIComponent(id)}`, { signal }).then(readFacts);
/** The question about a place; without one it is about the whole world. */
export const around = (a: { at: LngLat; radius: number } | null) => (a ? `?${new URLSearchParams({ lon: a.at[0].toFixed(2), lat: a.at[1].toFixed(2), radius: String(Math.ceil(a.radius)) })}` : '');
/** Around a place, or the most common models of the whole world. */
export const getAircraft = (where: { at: LngLat; radius: number } | null, signal?: AbortSignal) => api<unknown>(`/live/aircraft${around(where)}`, { signal }).then(readSight);

/** Along the orbit, m/s: what is meant by the speed of a satellite. Over the ground it is another one, and none at all for one that hangs over a place. */
export function orbital(altitude: number, motion: number): number {
  const pull = 3.986004418e14;
  const axis = Math.cbrt(pull / ((motion * 2 * Math.PI) / 86_400) ** 2);
  return Math.sqrt(pull * Math.max(0, 2 / (6_371_000 + altitude) - 1 / axis));
}

/** Codes a crew sets when something is wrong. */
export const EMERGENCY = new Set(['7500', '7600', '7700']);
export const title = (a: Aircraft) => a.flight ?? a.registration ?? a.id.toUpperCase();
export const fixOf = (a: Aircraft, color: string): AircraftFix => ({ key: a.key, time: a.time, position: a.position, altitude: a.ground ? 0 : (a.altitude ?? 0), speed: a.speed ?? 0, course: a.course ?? 0, climb: a.ground ? 0 : (a.climb ?? 0), color });
