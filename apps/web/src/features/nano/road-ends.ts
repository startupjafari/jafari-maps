import type { LngLat } from '@jafari/maps';
import { roadDict } from '../../i18n/nano-road';
import { ApiError, nearestSettlement, search } from '../../lib/api';
import { datasets } from '../../lib/data';
import { haversine } from '../../lib/geo';
import { nav } from '../../lib/nav';
import { locate, whereIAm } from '../../map/me';
import { loadPlaces, places as saved } from '../places/store';
import { named, type Point } from './day-find';
import { same } from './day-same';
import { isHere } from './road-words';
import type { Answer, Doing } from './turns';

export type Said = Pick<Answer, 'title' | 'text'>;

/** Places by their names; those that were not found are named. */
export async function placesOf(names: readonly string[], d: Doing): Promise<{ found: Point[] } | { lost: string[] }> {
  if (!saved.get().items) await loadPlaces().catch(() => {});
  // "Абая 10, Сатпаева 22 в Алматы": the town is of all the addresses.
  const cut = names.map((n) => /^(.*\d\S*)\s+(?:в|во|in)\s+(\p{L}.*)$/iu.exec(n));
  const town = cut.find((m) => m)?.[2] ?? null;
  const short = names.map((n, i) => cut[i]?.[1] ?? n);
  const late = new Set<string>();
  const [streets, others] = await Promise.all([true, false].map((is) => {
    const list = short.filter((n) => !isHere(n) && (town !== null && /\d/.test(n)) === is);
    return list.length ? named(list, is ? town : null, d, late).then((r) => new Map(list.map((n, i) => [n, r[i] ?? null]))) : new Map<string, Point | null>();
  }));
  const at = (n: string): Point | null => (isHere(n) ? myPlace(d) : (streets!.get(n) ?? others!.get(n) ?? null));
  const found = short.map(at);
  const lost = short.filter((_, i) => !found[i]);
  return lost.length ? { lost } : { found: found as Point[] };
}

const FAR = 150_000;
const KNOWN = new Set(['country', 'state', 'city', 'town']);
/** "To Kok-Tobe" from Almaty is the hill above it, not a village of that name a thousand kilometres away; a town that far is meant itself. */
export async function nearer(p: Point, name: string, by: LngLat, d: Doing): Promise<Point> {
  const dataset = datasets.get().current?.id;
  if (!dataset || haversine(p.at, by) < FAR) return p;
  const hits = await search({ q: name, lang: d.lang, limit: 10, near: by, dataset }, d.signal).catch(() => []);
  d.signal.throwIfAborted();
  // The search knows both: the far one is told by where it is.
  const own = hits.find((h) => haversine(h.position, p.at) < 20_000);
  if (own && KNOWN.has(own.class)) return p;
  const close = hits.filter((h) => haversine(h.position, by) < FAR && !KNOWN.has(h.class) && same(h.name, name));
  if (!own && (await search({ q: name, lang: d.lang, limit: 6, dataset }, d.signal).catch(() => [])).some((h) => KNOWN.has(h.class) && haversine(h.position, p.at) < 20_000)) return p;
  const best = close.sort((a, b) => haversine(a.position, by) - haversine(b.position, by))[0];
  return best ? { name: best.name, at: best.position } : p;
}

/** Where the person is, if the browser has told it already; nothing is asked for here. */
export function myPlace(d: Doing): Point | null {
  const at = whereIAm() ?? nav.get().here;
  return at && { name: roadDict[d.lang].here, at };
}
/** The same, but the browser may ask the person: only when they want to be led. */
export async function askPlace(d: Doing): Promise<Point | null> {
  const at = await locate();
  return at && { name: roadDict[d.lang].here, at };
}

/** A beginning that nobody has named: the place that was shown last, or the middle of a map that is near enough. `told`: it was named. */
export async function startOf(name: string | null, d: Doing): Promise<{ at: Point; told: boolean } | { lost: string[] } | null> {
  if (name && !isHere(name)) {
    const r = await placesOf([name], d);
    return 'lost' in r ? r : { at: r.found[0]!, told: true };
  }
  const mine = myPlace(d);
  if (mine) return { at: mine, told: true };
  const last = d.last?.places.at(-1);
  if (last && (last.class !== 'country' && !last.wide)) return { at: { name: last.name, at: last.at }, told: false };
  const { center, zoom } = d.map.camera();
  const dataset = datasets.get().current?.id;
  if (zoom < 9 || !dataset) return null;
  const town = await nearestSettlement(center, d.lang, dataset, d.signal).catch(() => null);
  return { at: { name: town?.name ? `${roadDict[d.lang].centre} (${town.name})` : roadDict[d.lang].centre, at: center }, told: false };
}

/** Why a way was not found, in words. */
export function whyNot(e: unknown, d: Doing): Said {
  const w = roadDict[d.lang];
  if (!(e instanceof ApiError)) throw e;
  if (e.status >= 500 || e.status === 429 || e.code === 'offline' || e.code === 'timeout') return w.busy;
  if (e.code === 'point_too_far') return w.far;
  if (e.code === 'no_route' || e.code === 'no_border_route') return w.none;
  if (e.status === 404 && e.code === 'not_found') return w.oldServer;
  return w.noRoads;
}

export const midOf = (points: readonly LngLat[]): LngLat => [points.reduce((s, p) => s + p[0], 0) / points.length, points.reduce((s, p) => s + p[1], 0) / points.length];
