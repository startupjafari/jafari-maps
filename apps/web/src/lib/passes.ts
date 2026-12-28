import type { LngLat } from '@jafari/maps';
import { ApiError, api } from './api';
import { type LayerSource, readSource } from './catalog';
import { SAT_KINDS, type SatKind } from './flyers';
import { timeOf } from './freshness';
import { isObject } from './storage';

/** When satellites pass over a place: `/api/v1/live/passes`, docs/API.md. Times are milliseconds, angles degrees. */
export interface Look {
  time: number;
  azimuth: number;
  elevation: number;
}
export interface Who {
  id: number;
  name: string;
  kind: SatKind;
}
export interface Pass extends Who {
  /** `null`: more than a day before the first or after the last computed time. */
  start: Look | null;
  highest: Look;
  end: Look | null;
  /** While the Sun shines on it and the sky is dark. */
  lit: { start: Look; highest: Look; end: Look } | null;
  eye: boolean;
}
export interface Passes {
  to: number;
  passes: readonly Pass[];
  always: readonly (Who & { azimuth: number; elevation: number })[];
  outdated: readonly Who[];
  source: LayerSource | null;
}

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const number = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null);

function readLook(v: unknown): Look | null {
  if (!isObject(v)) return null;
  const [time, azimuth, elevation] = [timeOf(v.time), number(v.azimuth), number(v.elevation)];
  return time === null || azimuth === null || elevation === null ? null : { time, azimuth, elevation };
}
function readWho(v: unknown): Who | null {
  const id = isObject(v) ? number(v.id) : null;
  if (!isObject(v) || id === null) return null;
  return { id, name: typeof v.name === 'string' && v.name ? v.name : String(id), kind: SAT_KINDS.find((k) => k === v.kind) ?? 'other' };
}

export function readPasses(v: unknown): Passes {
  const o = isObject(v) ? v : {};
  const passes = list(o.passes).flatMap((p): Pass[] => {
    const who = readWho(p);
    if (!who || !isObject(p)) return [];
    const highest = readLook(p.highest);
    if (!highest) return [];
    const l = isObject(p.lit) ? { start: readLook(p.lit.start), highest: readLook(p.lit.highest), end: readLook(p.lit.end) } : null;
    const lit = l?.start && l.highest && l.end ? { start: l.start, highest: l.highest, end: l.end } : null;
    return [{ ...who, start: readLook(p.start), highest, end: readLook(p.end), lit, eye: p.eye === true && lit !== null }];
  });
  const always = list(o.always).flatMap((a) => {
    const [who, look] = [readWho(a), isObject(a) ? readLook({ ...a, time: 0 }) : null];
    return who && look ? [{ ...who, azimuth: look.azimuth, elevation: look.elevation }] : [];
  });
  return { to: timeOf(o.to) ?? 0, passes, always, outdated: list(o.outdated).flatMap((w) => readWho(w) ?? []), source: readSource(o.source) };
}

/** Most servers have the source off: they are not asked again at every card. */
const AGAIN = 5 * 60_000;
let off = 0;
/** `null`: this server tells nothing about satellites. */
export async function getPasses(at: LngLat, satellite: number | null, signal?: AbortSignal, owner: string | null = null): Promise<Passes | null> {
  if (Date.now() - off < AGAIN) return null;
  try {
    const q = new URLSearchParams({ lon: String(at[0]), lat: String(at[1]), ...(satellite === null ? (owner ? { owner } : {}) : { satellite: String(satellite) }) });
    return readPasses(await api<unknown>(`/live/passes?${q}`, { signal }));
  } catch (e) {
    if (!(e instanceof ApiError) || (e.status !== 409 && e.status !== 404)) throw e;
    // A satellite that is not in the list is no reason to forget the others.
    if (e.status === 409) off = Date.now();
    return null;
  }
}

/** What a person is told of: of a pass that is seen only the part that is seen. */
export const told = (p: Pass) => (p.eye && p.lit ? p.lit : p);

/** Those that are not over yet, seen ones and others, in the order of time. */
export function sorted(passes: readonly Pass[], now: number): { seen: Pass[]; rest: Pass[] } {
  const left = passes.filter((p) => (told(p).end?.time ?? Infinity) > now);
  return { seen: left.filter((p) => p.eye), rest: left.filter((p) => !p.eye) };
}

export const side = (azimuth: number) => Math.round(azimuth / 45) % 8;
/** 0 low, 1 halfway, 2 high, 3 nearly overhead. */
export const height = (elevation: number) => (elevation < 25 ? 0 : elevation < 50 ? 1 : elevation < 75 ? 2 : 3);

/** Whether the clock of the reader may differ from that of the place: by the Sun, as borders of time zones are not known here. */
export const otherClock = (lng: number, now = new Date()) => Math.abs(((lng / 15 + now.getTimezoneOffset() / 60 + 36) % 24) - 12) > 1.25;
