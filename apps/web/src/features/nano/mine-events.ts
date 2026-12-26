import type { Bounds, Language, LngLat } from '@jafari/maps';
import { ApiError } from '../../lib/api';
import { getMarks, getThing } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { inside } from './answers';
import { type EventMark, type EventMarks, type EventSource, getEventMarks, getSummary, type Happening, type Kind, LEVELS } from '../command/model';
import type { Danger } from './judge';
import { boxAround, type Gale, near, reachTo, readGale } from './mine-geo';

/* What happens around many objects at once. Their places do not leave the page: the server is only asked about squares of whole degrees. */

export type Hazard = Exclude<Danger, 'weather'>;
/** The usual distance, km, and how far back it is looked. */
export const AROUND: Record<Hazard, { kind: Kind; km: number; days: number }> = {
  quakes: { kind: 'earthquake', km: 300, days: 30 }, fires: { kind: 'fire', km: 50, days: 1 }, volcanoes: { kind: 'volcano', km: 300, days: 30 }, storms: { kind: 'storm', km: 1000, days: 7 }, air: { kind: 'air', km: 25, days: 1 },
};
export const HAZARDS = Object.keys(AROUND) as Hazard[];

/** Waits as the server asks when it is busy. */
export async function calmly<T>(ask: () => Promise<T>, signal: AbortSignal): Promise<T> {
  for (let i = 0; ; i++) {
    try {
      return await ask();
    } catch (e) {
      if (signal.aborted || i > 3 || !(e instanceof ApiError) || (e.status !== 503 && e.status !== 429)) throw e;
      await new Promise((r) => setTimeout(r, Math.min(8, e.retryAfter ?? i + 1) * 1000));
    }
  }
}
/** So many at a time. */
export async function each<T, R>(list: readonly T[], at: number, one: (x: T) => Promise<R>): Promise<R[]> {
  const out: R[] = [];
  let next = 0;
  await Promise.all(Array.from({ length: Math.min(at, list.length) }, async () => {
    while (next < list.length) {
      const i = next++;
      out[i] = await one(list[i]!);
    }
  }));
  return out;
}

/** One answer has no more marks than 2000; here a mark is an event. */
const FULL = 1500;
const CLOSEST = 24;
/** Requests for one kind. What does not fit is said, not left out in silence. */
const MOST = 24;

/** Whether the square comes within `km` of any of the points; a little more is taken than needed. */
function touches(points: readonly LngLat[], [w, s, e, n]: Bounds, km: number): boolean {
  const dy = km / 111;
  const dx = dy / Math.max(0.05, Math.cos((Math.min(85, Math.max(Math.abs(s), Math.abs(n)) + dy) * Math.PI) / 180));
  return points.some(([x, y]) => y >= s - dy && y <= n + dy && ((x >= w - dx && x <= e + dx) || x + 360 <= e + dx || x - 360 >= w - dx));
}
const boxOf = (m: EventMark): Bounds => m.bounds ?? [m.at[0], m.at[1], m.at[0], m.at[1]];
const union = (list: readonly EventMark[]) => list.map(boxOf).reduce(([a, b, c, d], [w, s, e, n]): Bounds => [Math.min(a, w), Math.min(b, s), Math.max(c, e), Math.max(d, n)]);
const over = ([a, b, c, d]: Bounds, [w, s, e, n]: Bounds) => a <= e && w <= c && b <= n && s <= d;
/** Several at the very same point: one stands for them. */
const together = (m: EventMark, kind: Kind): Happening => ({
  id: `${kind}/${m.at}`, source: '', object: '', kind, level: [...LEVELS].reverse().find((l) => m.by[l]) ?? 'info', value: null, names: {}, at: 0, position: m.at, observed: null, status: 'local', also: [],
});

/** All events that can be within `km` of any point. First where there are any, then only what is near, so that the fires of a continent are not carried over for ten shops. */
export async function eventsAround(points: readonly LngLat[], km: number, kind: Kind, since: number, signal: AbortSignal, ask: (box: Bounds, zoom: number) => Promise<EventMarks> = (bbox, zoom) => calmly(() => getEventMarks({ bbox, since, kinds: [kind] }, zoom, signal), signal)): Promise<{ events: Happening[]; whole: boolean }> {
  if (!points.length) return { events: [], whole: true };
  const found = new Map<string, Happening>();
  let [left, whole] = [MOST, true];
  const get = async (box: Bounds, zoom: number) => (left-- > 0 ? (await ask(box, zoom)).marks : ((whole = false), []));
  const keep = (list: readonly EventMark[]) => {
    for (const m of list) {
      const e = m.event ?? together(m, kind);
      found.set(e.id, e);
    }
  };
  const look = async (box: Bounds, depth: number): Promise<void> => {
    const wide = Math.max(0.01, box[2] - box[0]);
    const marks = await get(box, Math.max(1, Math.min(20, Math.round(Math.log2(1350 / wide)))));
    const close = marks.filter((m) => touches(points, boxOf(m), km));
    keep(close.filter((m) => m.event));
    const groups = close.filter((m) => !m.event);
    const parts: { box: Bounds; one: boolean }[] = [];
    const cut = (list: readonly EventMark[]) => {
      if (!list.length) return;
      const b = union(list);
      if (list.length === 1 || marks.reduce((s, m) => s + (over(boxOf(m), b) ? m.n : 0), 0) <= FULL) return void parts.push({ box: b, one: list.length === 1 && list[0]!.n > FULL });
      const by = b[2] - b[0] > b[3] - b[1] ? 0 : 1;
      const sorted = [...list].sort((p, q) => p.at[by]! - q.at[by]!);
      cut(sorted.slice(0, sorted.length >> 1));
      cut(sorted.slice(sorted.length >> 1));
    };
    cut(groups);
    await each(parts, 4, async (p) => {
      if (p.one && depth < 4) return look(p.box, depth + 1);
      keep(await get(p.box, CLOSEST));
    });
  };
  await look(boxAround(points, km), 0);
  return { events: [...found.values()], whole };
}

export interface Known {
  /** Hazards whose sources have data now; the others are not known, which is not "nothing". */
  known: Hazard[];
  sources: EventSource[];
  now: number;
}
export async function whatIsKnown(hazards: readonly Hazard[], signal: AbortSignal): Promise<Known> {
  const s = await calmly(() => getSummary({ bbox: null, since: Date.now() - 86_400_000, kinds: hazards.map((h) => AROUND[h].kind) }, signal), signal);
  const sources = s.sources.filter((x) => x.enabled && x.loaded && x.status !== 'unavailable' && hazards.some((h) => AROUND[h].kind === x.kind));
  return { known: hazards.filter((h) => sources.some((x) => x.kind === AROUND[h].kind)), sources, now: s.now };
}

/** Where a storm is, how far its wind reaches and where its centre may go. */
export interface Storm {
  event: Happening;
  gale: Gale | null;
  cone: LngLat[][][] | null;
}
export async function stormsNow(signal: AbortSignal, lang: Language, since: number): Promise<Storm[]> {
  const dataset = datasets.get().current?.id ?? '';
  const { marks } = await calmly(() => getEventMarks({ bbox: null, since, kinds: ['storm'] }, CLOSEST, signal), signal);
  return each(marks.flatMap((m) => m.event ?? []), 3, async (event): Promise<Storm> => {
    const [lon, lat] = event.position;
    const box: Bounds = [Math.max(-180, lon - 45), Math.max(-85, lat - 35), Math.min(180, lon + 45), Math.min(85, lat + 35)];
    const none = (e: unknown) => {
      if (signal.aborted) throw e;
      return null;
    };
    const [card, marks] = await Promise.all([
      getThing({ source: event.source, id: event.object }, lang, signal).catch(none),
      getMarks({ dataset, layers: [event.source], bbox: box, zoom: 4, among: 1, beside: [], q: '', lang }, signal).catch(none),
    ]);
    const cone = marks?.[event.source]?.shapes.find((s) => s.id === `${event.object}-cone`)?.areas ?? null;
    return { event, gale: readGale(card?.props.find((p) => p.id === 'gale')?.value), cone: cone?.length ? cone : null };
  });
}

export interface Hit {
  object: number;
  km: number;
  n: number;
  event: Happening;
  /** For a storm: in its wind, or where its centre is expected. Without one only the distance to the centre is known. */
  zone?: 'wind' | 'cone';
}
/** `only`: just what lies in the wind or on the expected way. */
export function inStorms(points: readonly LngLat[], storms: readonly Storm[], km: number, only: boolean): Hit[] {
  const out = new Map<number, Hit>();
  const rank = (h: Hit) => (h.zone === 'wind' ? 0 : h.zone === 'cone' ? 1 : 2);
  for (const s of storms)
    for (const h of near(points, [s.event.position], 20_000)) {
      const p = points[h.object]!;
      const zone = s.gale && h.km <= reachTo(s.gale, s.event.position, p) ? 'wind' : s.cone && inside(p, s.cone) ? 'cone' : undefined;
      if (!zone && (only || h.km > km)) continue;
      const hit: Hit = { object: h.object, km: h.km, n: 1, event: s.event, ...(zone && { zone }) };
      const old = out.get(h.object);
      if (!old || rank(hit) < rank(old) || (rank(hit) === rank(old) && hit.km < old.km)) out.set(h.object, hit);
    }
  return [...out.values()];
}
