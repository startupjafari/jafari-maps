import type { Bounds, LngLat } from '@jafari/maps';
import { LocateFixed, Navigation, Ruler } from 'lucide-react';
import { createElement } from 'react';
import { t } from '../../i18n';
import { className } from '../../i18n/classes';
import { nearDict } from '../../i18n/nano-near';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { api, ApiError, getElevations, getRoute, type Hit, isAbort, nearestSettlement, reverse, type RouteResponse, search } from '../../lib/api';
import { type Around, type AroundRequest, type Found, getAround, type LayerOf, thinned, type Where } from '../../lib/around';
import { datasets } from '../../lib/data';
import { boundsOf, haversine, inBounds } from '../../lib/geo';
import { clock, parseHours } from '../../lib/hours';
import { go, nav } from '../../lib/nav';
import { offsetsAt, type Open, openAt } from '../../lib/zones';
import { viewBounds } from '../../map/controller';
import { locate, whereMe } from '../../map/me';
import { measure } from '../measure/store';
import { setLabel, setPoints } from '../route/store';
import { frameOf } from './day-run';
import { find, type Place, squareAround } from './facts';
import NearView, { type Mark } from './NearView';
import { kindOf, type NearId, PLACES, ROUND } from './near-kinds';
import { CUISINES, type NearAsk, type NearWhere, type Trait } from './near-words';
import { closeNano, near, show } from './show';
import { nano } from './store';
import type { Answer, Doing } from './turns';
import WhatView from './WhatView';

type Row = NonNullable<Answer['rows']>[number];
const ROWS = 8;
/** Farther than this nobody walks to a pharmacy, metres in a straight line. */
const ON_FOOT = 1500;
const CIRCLE = 10_000;
const UNITS = new Set(['city', 'town', 'village', 'hamlet', 'suburb', 'district', 'region', 'state', 'country']);
const LARGE = new Set(['country', 'region', 'state']);

/** What cannot be answered, in words. */
class Said extends Error {
  constructor(readonly answer: Answer) {
    super('said');
  }
}
/** From where, and how that is told. */
interface From {
  at: LngLat;
  said: string;
  /** The middle of the map was taken because nobody knows better. */
  guessed?: boolean;
}

const wordsOf = (d: Doing) => ({ w: nearDict[d.lang], f: makeFormat(d.lang, t().units), n: (v: number, digits = 0) => num(d.lang, v, digits) });
const capital = (s: string) => `${s.charAt(0).toUpperCase()}${s.slice(1)}`;
const idOf = () => datasets.get().current?.id ?? '';
const turned = ([lon, lat]: LngLat): LngLat => [((((lon + 180) % 360) + 360) % 360) - 180, lat];

/** The layers of several kinds, each once. */
function together(kinds: readonly NearId[]): LayerOf[] {
  const all = new Map<string, Set<string> | null>();
  for (const l of kinds.flatMap((k) => kindOf(k).layers)) {
    const had = all.get(l.id);
    if (!l.categories) all.set(l.id, null);
    else if (had !== null) all.set(l.id, new Set([...(had ?? []), ...l.categories]));
  }
  return [...all].map(([id, c]) => (c ? { id, categories: [...c] } : { id }));
}
const ask = (d: Doing, r: Pick<AroundRequest, 'layers' | 'where' | 'limit'> & Partial<AroundRequest>) => getAround({ dataset: idOf(), lang: d.lang, ...r }, d.signal);

// -------------------------------------------------------------------- where --
/** What was shown last and is still seen, then where the user is if that may be known, then the middle of the map. */
async function here(d: Doing, start: Start): Promise<From> {
  const { w } = wordsOf(d);
  const shown = d.last?.places.findLast((p) => p.class !== 'event' && !p.wide && !LARGE.has(p.class));
  if (shown && start.view && start.zoom > 7 && inBounds(shown.at, start.view)) return { at: turned(shown.at), said: w.from.shown(shown.name) };
  const allowed = whereMe() ?? (await consent(d));
  if (allowed) return { at: allowed, said: w.from.me };
  if (start.zoom < 9) throw new Said(whereFrom(d));
  return { at: turned(start.centre), said: w.from.centre, guessed: true };
}
/** The browser is not asked a question here: only when it was answered "always" before. */
async function consent(d: Doing): Promise<LngLat | null> {
  const state = await navigator.permissions?.query({ name: 'geolocation' }).then((p) => p.state, () => null);
  if (state !== 'granted' || d.signal.aborted) return null;
  return locate();
}
const nearMe = (d: Doing) => ({ label: nearDict[d.lang].nearMe, icon: LocateFixed, run: () => void locate().then((p) => p && show(d.text)) });
const whereFrom = (d: Doing): Answer => ({ title: nearDict[d.lang].whereTitle, text: nearDict[d.lang].whereText, actions: [nearMe(d)] });

async function placed(d: Doing, name: string): Promise<Place> {
  const { w } = wordsOf(d);
  for (const q of [name, name.replace(/(?:ск|цк)ом\s+район\p{L}*$/iu, (x) => `${x.slice(0, 2)}ий район`)]) {
    const p = await find(q, d.lang, null, d.signal);
    if (p) return p;
  }
  throw new Said({ title: w.notFound(name), text: w.notFoundText });
}
/** From what point it is looked for; an area has none. */
async function pointOf(where: NearWhere, d: Doing, start: Start): Promise<From> {
  const { w } = wordsOf(d);
  if (where.in === 'me') {
    const at = whereMe() ?? (await locate());
    if (!at) throw new Said({ title: w.noMe, text: w.noMeText });
    return { at, said: w.from.me };
  }
  if (where.in !== 'place') return here(d, start);
  const p = await placed(d, where.name);
  if (p.wide || LARGE.has(p.class)) throw new Said({ title: w.tooWide(p.name), text: w.tooWideText });
  return { at: turned(p.at), said: w.from.place(p.name) };
}

interface Unit {
  name: string;
  where: Where;
  bounds: Bounds | null;
  at: LngLat;
}
/** A town or a district with its border on the map. */
async function unitOf(p: Place, d: Doing): Promise<Unit | null> {
  const box = LARGE.has(p.class) ? undefined : ([p.at[0] - 0.6, p.at[1] - 0.6, p.at[0] + 0.6, p.at[1] + 0.6] as Bounds);
  const hit = p.id ? null : (await search({ q: p.name, lang: d.lang, limit: 6, bbox: box, dataset: idOf() }, d.signal)).find((h) => UNITS.has(h.class) && h.score > 0.78);
  const id = p.id ?? hit?.id;
  if (!id || !/^[nwr]\d/.test(id)) return null;
  const at = turned(hit?.position ?? p.at);
  return { name: p.name, where: { unit: { id, at } }, bounds: hit?.bbox ?? p.bounds, at };
}
/** "This district": the parts of the address of a point, the smallest first. */
async function districtAt(at: LngLat, d: Doing): Promise<Unit | null> {
  const hits = await reverse(at, d.lang, idOf(), 5, d.signal);
  const parts = [...new Set(hits.flatMap((h) => (h.address ?? '').split(', ')))].filter((x) => /район|аудан|district|округ|borough|микрорайон|suburb/i.test(x));
  for (const q of parts.slice(0, 3)) {
    const own = (await search({ q, lang: d.lang, near: at, limit: 5, dataset: idOf() }, d.signal)).find((h) => ['district', 'suburb'].includes(h.class) && h.bbox && inBounds(at, h.bbox));
    if (own) return ofHit(own);
  }
  return null;
}
const ofHit = (h: Hit): Unit => ({ name: h.name, where: { unit: { id: h.id, at: h.position } }, bounds: h.bbox, at: h.position });
async function townAt(at: LngLat, d: Doing): Promise<Unit | null> {
  const h = await nearestSettlement(at, d.lang, idOf(), d.signal);
  return h && ofHit(h);
}
function drawnArea(d: Doing): LngLat[] {
  const { w } = wordsOf(d);
  const { kind, points } = measure.get();
  if (kind === 'area' && points.length > 2) return points.map(turned);
  throw new Said({ title: w.draw, text: w.drawText, actions: [{ label: w.drawOpen, icon: Ruler, run: () => (closeNano(), measure.set({ kind: 'area', points: [] }), go({ panel: 'measure' })) }] });
}

/** An area for a count: what it is, how it is told, and what of it is shown. */
async function areaOf(where: NearWhere, d: Doing, start: Start): Promise<{ where: Where; name: string; note: string; bounds: Bounds | null; ring?: LngLat[] }> {
  const { w, f } = wordsOf(d);
  if (where.in === 'drawn') {
    const ring = drawnArea(d);
    return { where: { area: ring }, name: w.countDrawn, note: '', bounds: boundsOf(ring), ring };
  }
  if (where.in === 'view') {
    if (!start.view || start.zoom < 7) throw new Said(whereFrom(d));
    return { where: { bbox: start.view }, name: w.countView, note: '', bounds: start.view };
  }
  const p = where.in === 'place' ? await placed(d, where.name) : null;
  const at = p ? turned(p.at) : (await here(d, start)).at;
  const unit = p ? await unitOf(p, d) : where.in === 'town' ? await townAt(at, d) : ((await districtAt(at, d)) ?? (await townAt(at, d)));
  if (unit) return { where: unit.where, name: unit.name, note: w.from.unit(unit.name), bounds: unit.bounds };
  if (p && (p.wide || LARGE.has(p.class))) throw new Said({ title: w.tooWide(p.name), text: w.tooWideText });
  return circle(p?.name ?? w.origin, at, d, f.distance(CIRCLE));
}
const circle = (name: string, at: LngLat, d: Doing, dist: string) => ({ where: { at, radius: CIRCLE } as Where, name: nearDict[d.lang].countCircle(name, dist), note: '', bounds: squareAround(at, (CIRCLE * 2) / 1000) });

// --------------------------------------------------------------- the nearest --
interface Seen extends Around {
  now: Open;
  /** Metres and seconds by road. */
  road: { m: number; s: number } | null;
}
const named = (h: Pick<Around, 'name' | 'category' | 'attrs'>, kind: string) => h.name ?? h.attrs.brand ?? h.attrs.operator ?? kind;

function timed(list: readonly Around[], countries: Found['countries'], now: Date): Seen[] {
  return list.map((h) => {
    const week = h.attrs.opening_hours ? parseHours(h.attrs.opening_hours) : null;
    return { ...h, now: openAt(week, offsetsAt(countries[h.dataset] ?? [], h.position, now), now), road: null };
  });
}
function hoursOf(h: Seen, d: Doing): string {
  const { w } = wordsOf(d);
  const raw = h.attrs.opening_hours;
  if (!raw) return w.hoursUnknown;
  if (/^24\/7$/.test(raw.trim())) return w.always;
  if (!h.now) return parseHours(raw) ? w.zoneUnknown : raw;
  const at = h.now.until === null ? null : clock(h.now.until);
  return h.now.is === 'open' ? (at ? w.openUntil(at) : w.open) : at ? w.closedUntil(at) : w.closed;
}
/** By road from one point to several; `null`: nobody knows the way. */
async function byRoad(from: LngLat, to: readonly LngLat[], profile: 'car' | 'foot', d: Doing): Promise<({ m: number; s: number } | null)[]> {
  try {
    const m = await api<{ durations: (number | null)[][]; distances: (number | null)[][] }>(`/matrix?dataset=${encodeURIComponent(idOf())}`, { method: 'POST', body: { profile, points: [from, ...to], sources: [0], lang: d.lang }, signal: d.signal });
    return to.map((_, i) => {
      const [s, far] = [m.durations[0]?.[i + 1], m.distances[0]?.[i + 1]];
      return s == null || far == null ? null : { m: far, s };
    });
  } catch (e) {
    if (isAbort(e)) throw e;
    return to.map(() => null);
  }
}

/** Wider and wider, until there is enough of what is asked for. */
async function widening(d: Doing, at: LngLat, r: Omit<Parameters<typeof ask>[1], 'where'>, enough: (f: Found) => boolean): Promise<{ found: Found; radius: number }> {
  let found: Found = { hits: [], countries: {}, total: 0, by: {}, length: null };
  let radius = 1500;
  for (const next of [1500, 5000, 20_000, 60_000]) {
    radius = next;
    found = await ask(d, { ...r, where: { at, radius } });
    // The nearest hundred is all there: farther ones will not get into it.
    if (enough(found) || found.total >= r.limit) break;
  }
  return { found, radius };
}

type Finding = Extract<NearAsk, { is: 'find' }>;
async function nearest(q: Finding, d: Doing, start: Start) {
  const { w, f, n } = wordsOf(d);
  const kind = q.kind ? kindOf(q.kind) : null;
  const one = kind?.one[d.lang] ?? '';
  const many = kind?.many[d.lang] ?? '';
  const layers = q.kind ? kindOf(q.kind).layers : together(q.q ? ['shop', 'food', 'pharmacy', 'bank', 'atm', 'fuel', 'hotel', 'clinic', 'gym', 'sight', 'post', 'school'] : PLACES);
  const cuisine = q.cuisine ? CUISINES[q.cuisine]! : null;
  const now = new Date();
  const fits = (h: Seen) =>
    (!cuisine || cuisine.osm.test(h.attrs.cuisine ?? '') || new RegExp(cuisine.words, 'iu').test(h.name ?? '')) &&
    (!q.open || (q.open === 'always' ? /^24\/7$/.test(h.attrs.opening_hours?.trim() ?? '') : h.now?.is === 'open'));
  const BESIDE = 250;
  const common = {
    layers, limit: 100, q: q.q ?? undefined,
    ...(q.beside && { beside: { layers: kindOf(q.beside.kind).layers, radius: q.beside.inside ? 20 : q.beside.kind === 'parking' ? 150 : BESIDE } }),
  };
  const inside = q.where.in === 'drawn' || q.where.in === 'view' || q.where.in === 'district' || q.where.in === 'town';
  const area = inside ? await areaOf(q.where, d, start) : null;
  let from: From | null = area ? null : await pointOf(q.where, d, start);
  let found: Found;
  let radius = 0;
  if (area) found = await inUnit(d, area, common);
  else {
    const enough = (x: Found) => timed(x.hits, x.countries, now).filter(fits).length >= (q.open || cuisine ? 3 : 1);
    ({ found, radius } = await widening(d, from!.at, common, enough));
    // "The Alatau pharmacy" may as well be one in Alatau.
    if (!found.total && q.q && kind) {
      const p = await find(q.q, d.lang, null, d.signal).catch(() => null);
      if (p && !p.wide && !LARGE.has(p.class)) {
        from = { at: turned(p.at), said: w.from.place(p.name) };
        ({ found, radius } = await widening(d, from.at, { ...common, q: undefined }, enough));
      }
    }
  }
  if (d.signal.aborted) return;
  const all = timed(found.hits, found.countries, now);
  const list = all.filter(fits);
  const lacks = q.lacks.length ? w.lacks(q.lacks.map((l) => w.lack[l]).join(', ')) : '';
  const where = area ? area.note || `${area.name}.` : from!.said;
  const conditions = [q.beside && (q.beside.inside ? w.inside : (k: string) => w.beside(k, f.distance(common.beside!.radius)))(kindOf(q.beside.kind).one[d.lang]), cuisine && w.cuisine(cuisine.name[d.lang])];
  const more = from?.guessed ? [nearMe(d)] : [];
  if (!list.length) {
    const closed = all.filter((h) => h.now?.is === 'closed').length;
    const unknown = all.filter((h) => !h.now).length;
    const title = q.open && all.length ? w.openNone : area ? w.nothingIn(q.q ? w.named(q.q) : many) : w.nothing(q.q ? w.named(q.q) : many || cuisine?.name[d.lang] || '…', f.distance(radius));
    return d.answer({ title, text: [q.open && all.length ? w.openNoneText(n(closed), n(unknown)) : w.nothingText, ...conditions, lacks, where].filter(Boolean).join(' '), note: w.note, actions: more });
  }
  // The nearest in a straight line may be over a river.
  let best = list.slice(0, ROWS);
  let way = '';
  const foot = (!kind || !!kind.foot) && (best[Math.min(2, best.length - 1)]!.distance ?? 0) < ON_FOOT;
  if (from) {
    const roads = await byRoad(from.at, best.map((h) => h.position), foot ? 'foot' : 'car', d);
    best = best.map((h, i) => ({ ...h, road: roads[i]! }));
    if (roads.every((r) => r)) best.sort((a, b) => a.road!.s - b.road!.s);
    way = roads.some((r) => r) ? w.byRoad : w.straight;
  }
  if (d.signal.aborted) return;
  const farOf = (h: Seen) => (h.road ? `${f.distance(h.road.m)}, ${(foot ? w.walk : w.drive)(f.duration(h.road.s))}` : h.distance !== null ? f.distance(h.distance) : '');
  const label = (h: Seen) => named(h, h.category ? capital(one || className(h.category, d.lang)) : one);
  const marks: Mark[] = best.map((h, i) => ({ at: h.position, name: label(h), text: String(i + 1), run: () => flyTo(d, h.position) }));
  const first = best[0]!;
  const known = all.filter((h) => h.now).length;
  const answer: Answer = {
    title: q.open === 'now' && !q.one ? w.openTitle(label(first)) : from ? w.nearest(label(first), farOf(first)) : w.found(capital(many || w.open), n(found.total)),
    text: [
      first.address ? `${first.address}.` : '',
      `${capital(hoursOf(first, d))}.`,
      q.open === 'now' && w.openMany(n(list.length), n(all.length)), q.open && all.length > known && w.openUnknown(n(all.length - known)),
      ...conditions, lacks,
      !q.open && !cuisine && (area ? w.totalIn(n(found.total)) : w.total(n(found.total), f.distance(radius))),
      where,
    ].filter(Boolean).join(' '),
    rows: best.map((h, i): Row => ({ name: `${i + 1}. ${label(h)}`, value: [farOf(h), hoursOf(h, d)].filter(Boolean).join(' · '), run: () => flyTo(d, h.position) })),
    note: [`${w.note}.`, way, first.now && w.local].filter(Boolean).join(' '),
    actions: [{ label: w.go, icon: Navigation, run: () => routeFrom(from, first.position, label(first), foot ? 'foot' : 'car') }, ...more],
    view: () => createElement(NearView, { marks, from: from?.at ?? null, label: w.origin, ring: area?.ring }),
    how: { sources: [{ name: 'OpenStreetMap' }], method: from ? w.how.path : undefined, steps: q.open ? [{ name: w.hours, value: w.how.hours }] : undefined, limits: w.nothingText },
  };
  d.answer(answer);
  frame(d, [...(from ? [from.at] : []), ...best.map((h) => h.position)]);
}
/** The border may be missing on the map: then a circle, and it is told. */
async function inUnit(d: Doing, area: { where: Where; name: string; bounds: Bounds | null; note: string }, r: Omit<Parameters<typeof ask>[1], 'where'>): Promise<Found> {
  try {
    return await ask(d, { ...r, where: area.where });
  } catch (e) {
    if (!(e instanceof ApiError) || e.code !== 'no_border' || !('unit' in area.where)) throw e;
    const { f } = wordsOf(d);
    Object.assign(area, circle(area.name, area.where.unit.at, d, f.distance(CIRCLE)));
    return ask(d, { ...r, where: area.where });
  }
}
function routeFrom(from: From | null, to: LngLat, name: string, profile: 'car' | 'foot') {
  closeNano();
  setLabel(to, name);
  go({ profile });
  setPoints([from && !from.guessed ? from.at : (whereMe() ?? from?.at ?? null), to], true);
}
const flyTo = (d: Doing, at: LngLat) => d.map.flyTo({ center: near(at, d.map.camera().center[0]), zoom: Math.max(15.5, d.map.camera().zoom) });
/** Everything that is told of is seen. */
function frame(d: Doing, points: readonly LngLat[], most = 16) {
  nano.set({ phase: 'done', there: true });
  setTimeout(() => {
    if (d.signal.aborted) return;
    const lon = d.map.camera().center[0];
    const shot = frameOf(points.map((p) => near(p, points[0]![0])));
    if (shot?.center) d.map.flyTo({ ...shot, center: near(shot.center, lon), zoom: Math.min(shot.zoom ?? most, most), pitch: 0, bearing: 0 });
  }, 80);
}

// ------------------------------------------------------------------- around --
async function round(q: Extract<NearAsk, { is: 'round' }>, d: Doing, start: Start) {
  const { w, f, n } = wordsOf(d);
  const from = await pointOf(q.where, d, start);
  const RADIUS = 1000;
  const spot = reverse(from.at, d.lang, idOf(), 1, d.signal).then((h) => h[0] ?? null, () => null);
  const found: (Found | null)[] = [];
  for (let i = 0; i < ROUND.length; i += 3) found.push(...(await Promise.all(ROUND.slice(i, i + 3).map((k) => ask(d, { layers: kindOf(k).layers, where: { at: from.at, radius: RADIUS }, limit: 1 }).catch((e) => (e instanceof ApiError && e.status < 500 && e.status !== 429 ? null : Promise.reject(e)))))));
  if (d.signal.aborted) return;
  const at = await spot;
  const marks: Mark[] = [];
  const rows = ROUND.map((k, i): Row => {
    const kind = kindOf(k);
    const h = found[i]?.hits[0];
    if (!h) return { name: capital(kind.one[d.lang]), value: w.none };
    const name = named(h, capital(kind.one[d.lang]));
    marks.push({ at: h.position, name, text: String(marks.length + 1), run: () => flyTo(d, h.position) });
    return { name: `${marks.length}. ${capital(kind.one[d.lang])}: ${n(found[i]!.total)}`, value: `${name}, ${f.distance(h.distance ?? 0)}`, run: () => flyTo(d, h.position) };
  });
  const title = at?.name || at?.address;
  d.answer({
    title: title ? `${w.round}: ${title}` : w.round,
    text: [w.roundText(f.distance(RADIUS)), from.said].join(' '),
    rows, note: `${w.note}. ${w.nothingText}`, actions: from.guessed ? [nearMe(d)] : undefined,
    view: () => createElement(NearView, { marks, from: from.at, label: w.origin }),
    how: { sources: [{ name: 'OpenStreetMap' }] },
  });
  frame(d, [from.at, ...marks.map((m) => m.at)]);
}

// ----------------------------------------------------------------- how many --
async function count(q: Extract<NearAsk, { is: 'count' }>, d: Doing, start: Start) {
  const { w, n } = wordsOf(d);
  const kind = kindOf(q.kind);
  const where: NearWhere = q.where.in === 'here' || q.where.in === 'me' ? { in: 'district' } : q.where;
  const area = await areaOf(where, d, start);
  const found = await inUnit(d, area, { layers: kind.layers, limit: 100 });
  if (d.signal.aborted) return;
  const marks: Mark[] = found.hits.map((h) => ({ at: h.position, name: named(h, kind.one[d.lang]), run: () => flyTo(d, h.position) }));
  d.answer({
    title: found.total ? w.count(kind.many[d.lang], n(found.total)) : w.nothingIn(kind.many[d.lang]),
    text: [found.total ? w.countText(area.name) : w.nothingText, found.total > marks.length && w.shownOf(n(marks.length)), !found.total && area.note].filter(Boolean).join(' '),
    note: w.note,
    view: () => createElement(NearView, { marks, from: null, label: w.origin, ring: area.ring }),
    how: { sources: [{ name: 'OpenStreetMap' }], limits: w.nothingText },
  });
  const b = area.bounds;
  if (b) frame(d, [[b[0], b[1]], [b[2], b[3]]], 15);
  else if (marks.length) frame(d, marks.map((m) => m.at));
}

// ------------------------------------------------------------- along the way --
async function wayTo(q: Extract<NearAsk, { is: 'way' }>, d: Doing) {
  const { w, f, n } = wordsOf(d);
  const via = nav.get().via;
  let points: LngLat[];
  let ends: [string, string] | null = null;
  if (q.from && q.to) {
    const [a, b] = await Promise.all([placed(d, q.from), placed(d, q.to)]);
    points = [turned(a.at), turned(b.at)];
    ends = [a.name, b.name];
  } else if (via.length > 1 && via.every((p) => p)) points = (via as LngLat[]).map(turned);
  else throw new Said({ title: w.noWay, text: w.noWayText });
  const route = await getRoute({ profile: 'car', points, alternatives: 0, lang: d.lang, avoid: [] }, idOf(), d.signal).catch((e: unknown): Promise<RouteResponse> | null => (isAbort(e) ? Promise.reject(e) : null));
  const r = route?.routes[0];
  if (d.signal.aborted) return;
  if (!r) throw new Said({ title: w.noRoad, text: w.notFoundText });
  const line = thinned(r.geometry);
  d.map.setOverlay('nano-route', { type: 'line', coordinates: r.geometry, color: '#6ca8ff', width: 7, order: 21, outline: { color: '#0b1730', width: 2 } });
  const each = Math.max(3, Math.floor(ROWS / q.kinds.length));
  const parts: { kind: NearId; found: Found; pick: Around[]; gap: string }[] = [];
  for (const kind of q.kinds) {
    const found = await ask(d, { layers: kindOf(kind).layers, where: { line, radius: kindOf(kind).aside ?? 1000 }, limit: 100 });
    // Stops of a long way are wanted from all of it.
    const left = [...found.hits];
    const far = (h: Around, x: number) => Math.abs((h.along ?? 0) - x);
    const pick = Array.from({ length: Math.min(each, left.length) }, (_, i) => {
      const x = ((i + 0.5) * r.distance) / each;
      return left.splice(left.indexOf(left.reduce((a, b) => (far(b, x) < far(a, x) ? b : a))), 1)[0]!;
    });
    let gap = '';
    if (found.total === found.hits.length && found.total > 1 && kindOf(kind).aside) {
      const along = [0, ...found.hits.map((h) => h.along ?? 0), r.distance];
      const [from, long] = along.slice(1).reduce<[number, number]>((best, x, i) => (x - along[i]! > best[1] ? [along[i]!, x - along[i]!] : best), [0, 0]);
      if (long > 30_000) gap = w.gap(kindOf(kind).one[d.lang], f.distance(long), f.distance(from));
    }
    parts.push({ kind, found, pick, gap });
  }
  if (d.signal.aborted) return;
  const stops = parts.flatMap((p) => p.pick.map((h) => ({ h, kind: p.kind }))).sort((a, b) => (a.h.along ?? 0) - (b.h.along ?? 0));
  const total = parts.map((p) => `${kindOf(p.kind).many[d.lang]}: ${n(p.found.total)}`).join(', ');
  const name = (h: Around, kind: NearId) => named(h, capital(kindOf(kind).one[d.lang]));
  const routed = () => {
    closeNano();
    if (ends) {
      setLabel(points[0]!, ends[0]);
      setLabel(points.at(-1)!, ends[1]);
    }
    go({ profile: 'car' });
    setPoints(points, true);
  };
  const marks: Mark[] = stops.map(({ h, kind }, i) => ({ at: h.position, name: name(h, kind), text: String(i + 1), run: () => flyTo(d, h.position) }));
  d.answer({
    title: !stops.length ? w.wayNone : ends ? w.way(ends[0], ends[1], total) : w.wayNow(total),
    text: [w.wayText(f.distance(r.distance), f.duration(r.duration), f.distance(Math.max(...q.kinds.map((k) => kindOf(k).aside ?? 1000)))), ...parts.map((p) => p.gap), stops.length && parts.some((p) => p.found.total > p.pick.length) && w.some(n(stops.length))].filter(Boolean).join(' '),
    rows: stops.map(({ h, kind }, i): Row => ({ name: `${i + 1}. ${name(h, kind)}`, value: [w.km(f.distance(h.along ?? 0)), w.aside(f.distance(h.distance ?? 0))].join(' · '), run: () => flyTo(d, h.position) })),
    note: w.note,
    actions: [{ label: w.go, icon: Navigation, run: routed }],
    view: () => createElement(NearView, { marks, from: null, label: w.origin, line: r.geometry }),
    how: { sources: [{ name: 'OpenStreetMap' }], limits: w.nothingText },
  });
  frame(d, r.geometry, 14);
}

// ---------------------------------------------------------- by a description --
const RING = 8;
async function like(q: Extract<NearAsk, { is: 'like' }>, d: Doing, start: Start) {
  const { w, f, n } = wordsOf(d);
  const kind = kindOf(q.kind);
  let where: Where;
  let said = '';
  let box: Bounds | null | undefined;
  if (q.where.in === 'place') {
    const p = await placed(d, q.where.name);
    const unit = q.where.around || p.wide ? null : await unitOf(p, d);
    box = unit?.bounds ?? p.bounds;
    where = unit?.where ?? (p.bounds && !q.where.around ? { bbox: p.bounds } : { at: turned(p.at), radius: 100_000 });
    said = w.from.place(p.name);
  } else if (q.where.in === 'drawn') where = { area: drawnArea(d) };
  else if (start.view && start.zoom >= 5 && start.zoom < 12 && q.where.in !== 'me') [where, said] = [{ bbox: start.view }, w.from.view];
  else {
    const from = await pointOf(q.where, d, start);
    [where, said] = [{ at: from.at, radius: 100_000 }, from.said];
  }
  const has = (t: Trait) => q.traits.includes(t);
  const r = { layers: kind.layers, limit: 100, order: 'size' as const, ...(has('forest') && { beside: { layers: kindOf('forest').layers, radius: 1000 } }) };
  const found = await ask(d, { ...r, where }).catch((e) => {
    // Without a border its box: a circle of a hundred kilometres is not a country.
    if (box && e instanceof ApiError && e.code === 'no_border') return ask(d, { ...r, where: { bbox: box } });
    throw e;
  });
  // The server orders by the size on the map, where the north is larger.
  let list = found.hits.filter((h) => h.size?.area).sort((a, b) => b.size!.area! - a.size!.area!);
  const checked = list.length;
  if (has('island')) list = list.filter((h) => (h.size?.largest_hole ?? 0) > 1000);
  const heights = new Map<string, { at: number; relief: number }>();
  if ((has('mountains') || has('high')) && list.length) {
    // Heights on a ring of three kilometres around its shore.
    const ringOf = (h: Around): LngLat[] => {
      const b = h.bbox ?? [...h.position, ...h.position];
      const up = 3 / 111.32;
      const side = up / Math.max(0.05, Math.cos((h.position[1] * Math.PI) / 180));
      const [cx, cy, rx, ry] = [(b[0]! + b[2]!) / 2, (b[1]! + b[3]!) / 2, (b[2]! - b[0]!) / 2 + side, (b[3]! - b[1]!) / 2 + up];
      return [h.position, ...Array.from({ length: RING }, (_, i): LngLat => [cx + rx * Math.cos((i * Math.PI * 2) / RING), cy + ry * Math.sin((i * Math.PI * 2) / RING)])];
    };
    const points = list.flatMap(ringOf);
    const all: (number | null)[] = [];
    for (let i = 0; i < points.length; i += 250) all.push(...(await getElevations(points.slice(i, i + 250), idOf(), d.signal).catch((e) => (isAbort(e) ? Promise.reject(e) : points.slice(i, i + 250).map(() => null)))));
    list.forEach((h, i) => {
      const own = all.slice(i * (RING + 1), (i + 1) * (RING + 1));
      const some = own.filter((x) => x !== null);
      if (own[0] != null && some.length > RING / 2) heights.set(h.id, { at: own[0], relief: Math.max(...some) - own[0] });
    });
    if (!heights.size) throw new Said({ title: w.likeNone, text: w.noHeights });
    if (has('mountains')) list = list.filter((h) => (heights.get(h.id)?.relief ?? 0) > 400);
    if (has('high')) list = list.filter((h) => (heights.get(h.id)?.at ?? 0) > 1500).sort((a, b) => heights.get(b.id)!.at - heights.get(a.id)!.at);
  }
  if (has('town')) {
    const some = list.slice(0, 24);
    const towns: boolean[] = [];
    for (let i = 0; i < some.length; i += 6) towns.push(...(await Promise.all(some.slice(i, i + 6).map((h) => nearestSettlement(h.position, d.lang, idOf(), d.signal).then((x) => !!x && haversine(x.position, h.position) < 10_000, (e) => (isAbort(e) ? Promise.reject(e) : false))))));
    list = some.filter((_, i) => towns[i]);
  }
  if (has('small')) list = [...list].reverse();
  if (d.signal.aborted) return;
  const traits = q.traits.map((x) => w.trait[x]).join('; ');
  const text = [w.likeText(n(checked), traits), said].filter(Boolean).join(' ');
  if (!list.length) return d.answer({ title: w.likeNone, text: `${text} ${w.likeNoneText}`, note: w.note });
  // One with a name is easier to talk of.
  if (!has('big') && !has('small') && !has('high')) list.sort((a, b) => Number(!!b.name) - Number(!!a.name));
  const best = list.slice(0, ROWS);
  const value = (h: Around) => {
    const x = heights.get(h.id);
    return [f.area(h.size!.area!), x && w.above(`${n(x.at)}\u00A0${t().units.m}`), has('island') && w.islands(n(h.size!.holes ?? 0))].filter(Boolean).join(' · ');
  };
  const label = (h: Around) => h.name ?? `${capital(kind.one[d.lang])} (${w.unnamed})`;
  const see = (h: Around) => (h.bbox ? d.map.fitBounds(h.bbox, { padding: 60, maxZoom: 14 }) : flyTo(d, h.position));
  const marks: Mark[] = best.map((h, i) => ({ at: h.position, name: label(h), text: String(i + 1), run: () => see(h) }));
  d.answer({
    title: w.like(label(best[0]!)), text,
    rows: best.map((h, i): Row => ({ name: `${i + 1}. ${label(h)}`, value: value(h), run: () => see(h) })),
    note: `${w.note}${heights.size ? ', Copernicus DEM' : ''}`,
    view: () => createElement(NearView, { marks, from: null, label: w.origin }),
    how: { sources: [{ name: 'OpenStreetMap' }, ...(heights.size ? [{ name: 'Copernicus DEM' }] : [])], limits: text },
  });
  const b = best[0]!.bbox;
  frame(d, b ? [[b[0], b[1]], [b[2], b[3]]] : [best[0]!.position], 14);
}

// ------------------------------------------------------------------------------
interface Start {
  centre: LngLat;
  zoom: number;
  view: Bounds | null;
}
export async function carry(d: Doing, q: NearAsk) {
  const { w } = wordsOf(d);
  // The planet turns while it is being thought: where the map was is asked for first.
  const c = d.map.camera();
  const start: Start = { centre: c.center, zoom: c.zoom, view: viewBounds() };
  if (!idOf()) return d.answer({ title: w.busy, text: w.busyText });
  await d.tour([], null);
  if (d.signal.aborted) return;
  nano.set({ phase: 'looking' });
  try {
    switch (q.is) {
      case 'find': return await nearest(q, d, start);
      case 'round': return await round(q, d, start);
      case 'count': return await count(q, d, start);
      case 'way': return await wayTo(q, d);
      case 'like': return await like(q, d, start);
      case 'this':
        d.answer({ title: w.what, text: w.whatText, view: () => createElement(WhatView, { d }) });
        return nano.set({ phase: 'done', there: true });
    }
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    nano.set({ phase: 'done', there: true });
    if (e instanceof Said) return d.answer(e.answer);
    if (!(e instanceof ApiError)) throw e;
    d.answer(e.code === 'too_many' ? { title: w.tooMany, text: w.tooManyText } : { title: w.busy, text: w.busyText });
  }
}
