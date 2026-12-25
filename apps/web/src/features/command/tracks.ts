import type { LngLat } from '@jafari/maps';
import { api } from '../../lib/api';
import { timeOf } from '../../lib/freshness';
import { isLngLat, isObject } from '../../lib/storage';
import type { LayerAccess } from '../places/layers';

/** Positions of the devices of an organization, docs/EVENTS.md: personal data. They are kept nowhere in the browser. */
export interface Fix {
  at: number;
  position: LngLat;
  /** Metres a second. */
  speed: number | null;
  /** Degrees from north. */
  heading: number | null;
}
export interface TrackSettings {
  enabled: boolean;
  days: number;
  most: number;
}
export interface LatestDevice extends Fix {
  id: string;
  name: string;
  /** Older than the server calls recent. */
  stale: boolean;
}
export interface Device {
  id: string;
  name: string;
  access: LayerAccess;
  created: number;
  last: number | null;
}
export interface Track {
  /** Between two of them the device was silent: nobody knows where it was. */
  segments: Fix[][];
  points: number;
  /** Seconds between points, when the server has thinned them out. */
  step: number;
  /** There is more than one answer holds. */
  more: boolean;
}

const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.filter(isObject) : []);
const text = (v: unknown) => (typeof v === 'string' ? v : '');
const number = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const fix = (v: unknown): Fix[] => {
  const at = isObject(v) ? timeOf(v.at) : null;
  return isObject(v) && at !== null && isLngLat(v.position) ? [{ at, position: v.position, speed: number(v.speed), heading: number(v.heading) }] : [];
};

export const readSettings = (v: unknown): TrackSettings => {
  const o = isObject(v) ? v : {};
  return { enabled: o.enabled === true, days: number(o.days) ?? 30, most: number(o.most_days) ?? 365 };
};
export const getSettings = (signal?: AbortSignal) => api<unknown>('/tracks/settings', { signal }).then(readSettings);
export const saveSettings = (body: { enabled?: boolean; days?: number }) => api<unknown>('/tracks/settings', { method: 'PATCH', body }).then(readSettings);

export interface Latest {
  devices: LatestDevice[];
  now: number;
}
export const readLatest = (v: unknown): Latest => {
  const o = isObject(v) ? v : {};
  return { now: timeOf(o.now) ?? Date.now(), devices: list(o.devices).flatMap((d) => (text(d.id) ? fix(d).map((f) => ({ ...f, id: text(d.id), name: text(d.name), stale: d.stale === true })) : [])) };
};
export const getLatest = (signal: AbortSignal) => api<unknown>('/tracks/latest', { signal }).then(readLatest);

export const readDevices = (v: unknown): Device[] =>
  list(v).map((d) => {
    const a = isObject(d.access) ? d.access : {};
    // What cannot be read is shown as the widest: nobody must think that a device is hidden when it is not.
    const role = a.role === 'editor' || a.role === 'admin' ? a.role : 'viewer';
    return { id: text(d.id), name: text(d.name), created: timeOf(d.created) ?? 0, last: timeOf(d.last), access: { role, users: Array.isArray(a.users) ? a.users.filter((u) => typeof u === 'string') : null } };
  });
export const getDevices = (signal: AbortSignal) => api<unknown>('/tracks/devices', { signal }).then(readDevices);
const one = (id: string) => `/tracks/devices/${encodeURIComponent(id)}`;
export const editDevice = (id: string, body: { name?: string | null; access?: LayerAccess }) => api(one(id), { method: 'PATCH', body });
export const deleteDevice = (id: string) => api(one(id), { method: 'DELETE' });

/** As the server checks it: these words are parts of addresses. */
const TAKEN = new Set(['latest', 'devices', 'settings', 'points', 'import']);
export const isDeviceId = (id: string) => /^[A-Za-z0-9._:-]{1,64}$/.test(id) && !TAKEN.has(id);

export const REASONS = ['invalid', 'future', 'too_old', 'repeated', 'too_fast'] as const;
export interface Imported {
  accepted: number;
  rejected: Record<(typeof REASONS)[number], number>;
}
/** The most a file may be, bytes. */
export const FILE_BYTES = 8 * 1024 * 1024;
export async function importTrack(device: string, format: 'gpx' | 'csv', file: Blob): Promise<Imported> {
  const v = await api<unknown>(`/tracks/import?${new URLSearchParams({ device, format })}`, { method: 'POST', body: file });
  const o = isObject(v) ? v : {};
  const r = isObject(o.rejected) ? o.rejected : {};
  return { accepted: number(o.accepted) ?? 0, rejected: Object.fromEntries(REASONS.map((k) => [k, number(r[k]) ?? 0])) as Imported['rejected'] };
}

/** Points in one answer; a longer period is thinned out so that it fits. */
const PAGE = 10_000;
export const stepFor = (ms: number) => {
  const s = ms / 1000;
  return s <= PAGE ? 0 : Math.ceil(s / (PAGE - 1));
};
export const readTrack = (v: unknown): Track => {
  const o = isObject(v) ? v : {};
  const segments = (Array.isArray(o.segments) ? o.segments : []).map((s) => (Array.isArray(s) ? s.flatMap(fix) : [])).filter((s) => s.length > 0);
  return { segments, points: segments.reduce((n, s) => n + s.length, 0), step: number(o.step) ?? 0, more: typeof o.next === 'string' };
};
export const getTrack = (id: string, from: number, to: number, signal: AbortSignal) =>
  api<unknown>(`/tracks/${encodeURIComponent(id)}?${new URLSearchParams({ from: new Date(from).toISOString(), to: new Date(to).toISOString(), step: String(stepFor(to - from)) })}`, { signal }).then(readTrack);

// ----------------------------------------------------------------- playing --

export interface Place {
  position: LngLat;
  /** The last thing received by this moment. */
  fix: Fix;
  /** The device is silent now: since when and until when. The mark stands. */
  silent: { since: number; until: number } | null;
}

/** Where the device was. Between two points of one segment on the way from one to the other, between two segments where it was last seen. */
export function placeAt(segments: readonly Fix[][], t: number): Place | null {
  let before: Fix | null = null;
  for (const s of segments) {
    const [first, last] = [s[0]!, s.at(-1)!];
    if (t < first.at) return before ? { position: before.position, fix: before, silent: { since: before.at, until: first.at } } : { position: first.position, fix: first, silent: null };
    if (t <= last.at) {
      // Up to ten thousand points and sixty frames a second.
      let [lo, hi] = [0, s.length - 1];
      while (hi - lo > 1) {
        const mid = (lo + hi) >> 1;
        if (s[mid]!.at <= t) lo = mid;
        else hi = mid;
      }
      const [a, b] = t >= s[hi]!.at ? [s[hi]!, s[hi]!] : [s[lo]!, s[hi]!];
      const k = b.at > a.at ? (t - a.at) / (b.at - a.at) : 0;
      // The short way, over the 180th meridian too.
      const dx = ((((b.position[0] - a.position[0] + 180) % 360) + 360) % 360) - 180;
      const x = a.position[0] + dx * k;
      return { position: [x > 180 ? x - 360 : x < -180 ? x + 360 : x, a.position[1] + (b.position[1] - a.position[1]) * k], fix: a, silent: null };
    }
    before = last;
  }
  return before && { position: before.position, fix: before, silent: null };
}

/** How long the mark stands where the device was silent, milliseconds of the viewer: hours of nothing are not worth waiting for. */
export const PAUSE = 1500;
export interface Playing {
  t: number;
  /** Of the pause that is on. */
  wait: number;
  done: boolean;
}
/** The next moment to show after `ms` of the viewer at `speed` times. */
export function advance(segments: readonly Fix[][], p: Playing, ms: number, speed: number): Playing {
  let { t, wait } = p;
  for (let i = 0; i < segments.length; i++) {
    const [start, end] = [segments[i]![0]!.at, segments[i]!.at(-1)!.at];
    if (t > end) continue;
    if (t < start) {
      // In the silence before this segment, wherever the viewer has put the slider.
      if (i > 0) {
        const left = (wait || PAUSE) - ms;
        if (left > 0) return { t, wait: left, done: false };
        ms = -left;
      }
      [t, wait] = [start, 0];
    }
    const need = (end - t) / speed;
    if (ms < need) return { t: t + ms * speed, wait: 0, done: false };
    ms -= need;
    const next = segments[i + 1];
    if (!next) return { t: end, wait: 0, done: true };
    // One step into the silence: `placeAt` tells of it, and the loop waits there.
    t = Math.min(end + 1, next[0]!.at);
  }
  return { t: segments.at(-1)?.at(-1)?.at ?? t, wait: 0, done: true };
}
