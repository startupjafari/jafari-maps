import type { Bounds, Language, LngLat } from '@jafari/maps';
import { api, ApiError, nearestSettlement } from '../../lib/api';
import { asked } from '../analytics/model';
import { type BizDone, type BizJob, type Cells, workBiz } from './biz-math';
import { aside, boxOf } from './land-data';
import { find, type Place } from './facts';
import { ofTable, saved } from './mine-objects';
import { own } from './own-store';
import { KINDS } from './site-kinds';
import { askSites, windowOf } from './site-run';
import type { Doing } from './turns';

export interface Branch {
  name: string;
  at: LngLat;
  /** Its row in the table. */
  row?: number;
}
export interface Branches {
  from: 'file' | 'saved' | 'net';
  list: Branch[];
  /** The server had more than it gives at once. */
  cut: boolean;
}

const inBox = ([x, y]: LngLat, [w, s, e, n]: Bounds) => x >= w && x <= e && y >= s && y <= n;

/** The town that was named, else the one on the screen. */
export async function townOf(name: string | null, d: Doing, dataset: string): Promise<Place | null | 'unknown'> {
  if (name) return (await find(name, d.lang, null, d.signal)) ?? 'unknown';
  const { center, zoom } = d.map.camera();
  const last = d.last?.places.findLast((p) => ['city', 'town', 'village'].includes(p.class));
  if (last) return last;
  if (zoom < 8) return null;
  const hit = await nearestSettlement(center, d.lang, dataset, d.signal).catch(() => null);
  return hit && { name: hit.name, at: hit.position, class: hit.class, bounds: hit.bbox, land: null };
}

/** Layers of the map where a business of any kind may be. */
const PLACES = [...new Set(Object.values(KINDS).flatMap((k) => k.rivals.map((l) => l.id)))];
interface Mark {
  at: LngLat;
  id: string;
  n: number;
  name?: string;
  category?: string;
}
/** A chain by its name, or all places of given layers. */
export async function onMap(q: string | null, layers: readonly { id: string; categories: readonly string[] }[] | null, box: Bounds, dataset: string, signal: AbortSignal): Promise<{ list: (Branch & { id: string })[]; cut: boolean }> {
  const ids = layers?.map((l) => l.id) ?? PLACES;
  const path = `/catalog/objects?dataset=${encodeURIComponent(dataset)}&layers=${ids.join()}&bbox=${box.map((v) => v.toFixed(4)).join()}&zoom=22${q ? `&q=${encodeURIComponent(q)}` : ''}`;
  type Answer = { layers: Record<string, { marks: Mark[]; total?: number; truncated?: boolean }> };
  let a: Answer | null = null;
  for (let i = 0; !a; i++) {
    try {
      a = await api<Answer>(path, { signal });
    } catch (e) {
      if (!(e instanceof ApiError) || ![429, 503].includes(e.status) || i > 5) throw e;
      await new Promise((r) => setTimeout(r, Math.min(3, e.retryAfter ?? 1) * 1000));
      signal.throwIfAborted();
    }
  }
  const seen = new Set<string>();
  let cut = false;
  const list = Object.entries(a.layers).flatMap(([id, l]) => {
    const only = layers?.find((x) => x.id === id)?.categories ?? [];
    cut ||= !!l.truncated;
    return l.marks.flatMap((m) => {
      // A group of several at one place at this zoom has no name of its own.
      if (m.n > 1) cut = true;
      if (m.n !== 1 || seen.has(m.id) || (only.length && !only.includes(m.category ?? ''))) return [];
      seen.add(m.id);
      return [{ id: m.id, name: m.name ?? '', at: m.at }];
    });
  });
  // The door and the building of one shop are two objects of the map.
  const once = list.filter((x, i) => !list.slice(0, i).some((y) => y.name === x.name && Math.hypot(y.at[0] - x.at[0], y.at[1] - x.at[1]) < 0.0003));
  return { list: once, cut };
}

const MOST = 500;
/** The open table first, then saved places. */
export async function ofUser(town: Place | null): Promise<Branches | null> {
  const box = town && windowOf(town);
  const fit = (list: readonly Branch[]) => list.filter((m) => !box || inBox(m.at, box));
  const file = own.get().table && ofTable();
  if (file?.list.length) {
    const list = fit(file.list.map(({ name, at, row }) => ({ name, at, row })));
    return { from: 'file', list: list.slice(0, MOST), cut: list.length > MOST };
  }
  const kept = await saved('any');
  const list = fit(kept.list.map(({ name, at }) => ({ name, at })));
  return list.length ? { from: 'saved', list: list.slice(0, MOST), cut: list.length > MOST } : null;
}

/** So many squares of people at once; a side of them, degrees. They have fixed corners, so they do not tell where a branch is. */
export const SQUARES = 16;
const SIDE = [0.5, 0.4] as const;
const known = new Map<string, Promise<{ ids: string[]; cells: Cells }>>();

/** `null`: too many squares. */
export async function peopleAround(boxes: readonly Bounds[], dataset: string, signal: AbortSignal): Promise<{ cells: Cells; ids: string[]; squares: number } | null> {
  const squares = new Map<string, Bounds>();
  for (const [w, s, e, n] of boxes)
    for (let x = Math.floor(w / SIDE[0]); x * SIDE[0] < e; x++)
      for (let y = Math.floor(s / SIDE[1]); y * SIDE[1] < n; y++) {
        squares.set(`${x},${y}`, [x * SIDE[0], y * SIDE[1], (x + 1) * SIDE[0], (y + 1) * SIDE[1]]);
        if (squares.size > SQUARES) return null;
      }
  const ask = (key: string, bbox: Bounds) => {
    const id = `${dataset} ${key}`;
    const old = known.get(id);
    if (old) return old;
    // The service wants something to count beside the people; the smallest layer there is.
    const one = askSites({ dataset, bbox: asked(bbox), radius: 200, groups: [{ id: 'none', layers: [{ id: 'transit', categories: ['subway_station'] }] }] }, signal).then((a) => ({ ids: a.cells, cells: { at: a.centres, people: a.own } }));
    known.set(id, one);
    one.catch(() => known.delete(id));
    return one;
  };
  const list = [...squares];
  const parts: { ids: string[]; cells: Cells }[] = [];
  await Promise.all(
    [0, 1, 2].map(async () => {
      for (let next = list.shift(); next; next = list.shift()) parts.push(await ask(...next));
    }),
  );
  const cells: Cells = { at: [], people: [] };
  const ids: string[] = [];
  const seen = new Set<string>();
  for (const p of parts)
    p.ids.forEach((id, i) => {
      if (seen.has(id) || !p.cells.people[i]) return;
      seen.add(id);
      ids.push(id);
      cells.at.push(p.cells.at[i]!);
      cells.people.push(p.cells.people[i]!);
    });
  return { cells, ids, squares: squares.size };
}

export const ROADS_MOST = 25;
/** What is reached by car in so many minutes. `null`: this server cannot tell. Without a road near there is no zone. */
export async function reachOf(list: readonly Branch[], minutes: number, lang: Language, dataset: string, signal: AbortSignal): Promise<LngLat[][][][] | null> {
  const out: LngLat[][][][] = list.map(() => []);
  const queue = list.map((b, i) => [b, i] as const);
  let old = false;
  const one = async () => {
    for (let next = queue.shift(); next && !old; next = queue.shift()) {
      const [b, i] = next;
      for (let tries = 0; ; tries++) {
        try {
          const a = await api<{ zones: { geometry: { coordinates: LngLat[][][] } }[] }>(`/reach?dataset=${encodeURIComponent(dataset)}`, { method: 'POST', body: { profile: 'car', point: b.at, minutes: [minutes], lang }, signal });
          out[i] = a.zones[0]?.geometry.coordinates ?? [];
          break;
        } catch (e) {
          if (!(e instanceof ApiError)) throw e;
          if ([429, 503].includes(e.status) && tries < 8) {
            await new Promise((r) => setTimeout(r, Math.min(5, e.retryAfter ?? 1) * 1000));
            signal.throwIfAborted();
            continue;
          }
          // There is no such service, or no road here.
          if (e.status === 405 || (e.status === 404 && e.code === 'not_found')) old = true;
          else if (e.status !== 404 && e.status !== 400) throw e;
          break;
        }
      }
    }
  };
  await Promise.all([one(), one()]);
  return old ? null : out;
}

export const computeBiz = <J extends BizJob>(job: J, signal: AbortSignal): Promise<BizDone<J>> => aside(() => new Worker(new URL('./biz-worker.ts', import.meta.url), { type: 'module' }), job, () => workBiz(job), signal);
export const boxesAround = (list: readonly { at: LngLat }[], km: number): Bounds[] => list.map((b) => boxOf([b.at], km * 1000));
