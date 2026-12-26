import type { Bounds, LngLat, Overlay } from '@jafari/maps';
import { ListChecks, LogIn, PenLine, ScrollText, Settings, Siren, Square } from 'lucide-react';
import { createElement } from 'react';
import { t } from '../../i18n';
import { answersDict } from '../../i18n/nano-answers';
import { riskDict } from '../../i18n/nano-risk';
import { TOWARDS } from '../../i18n/passes';
import { dayTime } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { api, ApiError, getElevations, getRoute, isAbort, nearestSettlement, type Route } from '../../lib/api';
import { getMarks, nameOf } from '../../lib/catalog';
import { haversine, zoomFor } from '../../lib/geo';
import { go, openCentre } from '../../lib/nav';
import { canEditLayers, isAdmin, session } from '../../lib/session';
import { mapArea } from '../../map/controller';
import MailAddress from '../auth/MailAddress';
import { openAuth } from '../auth/store';
import { type Drill, endDrill, getJournal, loadDrills, startDrill, writeDown } from '../command/duty';
import { entryText } from '../command/drill-text';
import { catalogStore } from '../layers/store';
import { getSummary, type Happening, type Kind, LEVELS } from '../command/model';
import { command, openTab, showEvent } from '../command/store';
import { placeOr, whereWas } from './answers';
import { CITIES } from './cities';
import Drawn from './Drawn';
import { forecastAt, magnitude, type Place, squareAround } from './facts';
import { calmly, each, eventsAround } from './mine-events';
import { dataset } from './mine-objects';
import { type Drift, drift, far, flood, largeWater, plume, ring, SPREAD, STILL, strips, type Wind, windAt } from './risk-geo';
import type { RiskAsk } from './risk-read';
import { NoData, tell, type Told, words } from './sky-run';
import type { Answer, Doing } from './turns';

type Ask<K extends RiskAsk['is']> = Extract<RiskAsk, { is: K }>;
const DAY = 86_400_000;
const HOUR = 3_600_000;
/** What counts as dangerous here, how far around, km, and how many days back when none were named. */
const LOOK: readonly { kind: Kind; km: number; days: number }[] = [
  { kind: 'earthquake', km: 300, days: 7 }, { kind: 'fire', km: 50, days: 1 }, { kind: 'flood', km: 300, days: 7 }, { kind: 'storm', km: 500, days: 7 }, { kind: 'volcano', km: 300, days: 30 },
];
const COLORS: Partial<Record<Kind, string>> = { earthquake: '#e5484d', fire: '#f2762e', flood: '#2f7de1', storm: '#8e4ec6', volcano: '#a3412b' };
const colorOf = (k: Kind) => COLORS[k] ?? '#8a8f98';
const SIGNS: Partial<Record<Kind, string>> = { earthquake: 'quake', fire: 'fire', flood: 'wave', storm: 'storm', volcano: 'volcano' };

/** How far an event is taken to reach, km. By its kind and strength only: a rule of thumb, and it is said to be one. */
export function reach(kind: Kind, value: number | null): number {
  if (kind === 'earthquake') return value === null || value < 5 ? 20 : value < 6 ? 50 : 100;
  return kind === 'volcano' ? 30 : kind === 'storm' ? 100 : 10;
}
/** Counting is by squares of a town. */
const MOST = 100;

const spot = (name: string, at: LngLat, km = 5): Place => ({ name, at, class: 'place', bounds: squareAround(at, km), land: null });
const circle = (at: LngLat, km: number, color: string, k = 0.14): Overlay => ({ type: 'fill', coordinates: [ring(at, km)], color, opacity: k, outline: { color, width: 2 }, order: 16 });
const pin = (at: LngLat, kind: Kind): Overlay => ({ type: 'points', coordinates: [at], color: colorOf(kind), width: 30, icons: [SIGNS[kind] ?? 'info'], outline: { color: '#ffffff', width: 2 }, order: 24 });

/** The strongest and the nearest first; those of the asked kind only. */
async function eventsBy(at: LngLat, d: Doing, only: Kind | null, km: number | null, days: number | null) {
  const list = LOOK.filter((x) => !only || x.kind === only);
  return each(only && !list.length ? [{ kind: only, km: 100, days: 7 }] : list, 3, async (x) => {
    const most = km ?? x.km;
    const { events } = await eventsAround([at], most, x.kind, Date.now() - (days ?? x.days) * DAY, d.signal);
    const found = events.map((e) => ({ e, km: haversine(at, e.position) / 1000 })).filter((h) => h.km <= most);
    const weight = (h: (typeof found)[number]) => LEVELS.indexOf(h.e.level) * 2 + (x.kind === 'earthquake' ? (h.e.value ?? 0) : 0) - h.km / most;
    return { kind: x.kind, km: most, found: found.sort((a, b) => weight(b) - weight(a)) };
  });
}

/** The event that is meant: the open one, or the most serious around the place. */
async function eventFor(where: string | null, kind: Kind | null, d: Doing): Promise<{ place: Place | null; event: Happening | null }> {
  const open = command.get().event;
  if (!where && open && (!kind || open.kind === kind)) return { place: null, event: open };
  const place = await placeOr(where, d);
  const found = (await eventsBy(place.at, d, kind, null, null)).flatMap((x) => x.found.slice(0, 1).map((h) => ({ ...h, share: h.km / x.km })));
  found.sort((a, b) => LEVELS.indexOf(b.e.level) - LEVELS.indexOf(a.e.level) || a.share - b.share);
  return { place, event: found[0]?.e ?? null };
}
/** The source as the list of layers calls it. */
const sourceOf = (e: Happening, d: Doing) => {
  const layer = catalogStore.get().catalog?.layers.find((l) => l.id === e.source);
  return layer ? nameOf(layer.names, d.lang, e.source) : e.source || riskDict[d.lang].kinds[e.kind];
};
async function called(e: Happening, d: Doing): Promise<string> {
  const what = magnitude(e, d.lang) || riskDict[d.lang].one[e.kind];
  const where = await whereWas(e, d).catch(() => '');
  return [what, where].filter(Boolean).join(', ');
}

// -------------------------------------------------------------------- news --
async function news(q: Ask<'news'>, d: Doing): Promise<Told> {
  const w = riskDict[d.lang];
  const f = words(d.lang);
  const p = await placeOr(q.where, d);
  const [groups, summary] = await Promise.all([
    eventsBy(p.at, d, null, q.km, q.days),
    calmly(() => getSummary({ bbox: null, since: Date.now() - DAY, kinds: LOOK.map((x) => x.kind) }, d.signal), d.signal),
  ]);
  const known = (k: Kind) => summary.sources.some((s) => s.kind === k && s.loaded && s.status !== 'unavailable');
  const loaded = summary.sources.filter((s) => s.loaded && s.status !== 'unavailable');
  const seen = groups.filter((g) => known(g.kind));
  const missing = groups.filter((g) => !known(g.kind)).map((g) => w.kinds[g.kind].toLocaleLowerCase(d.lang));
  const n = seen.reduce((s, g) => s + g.found.length, 0);
  const shown = seen.flatMap((g) => g.found.slice(0, 60).map((h) => ({ ...h, kind: g.kind })));
  const top = await each(seen.filter((g) => g.found.length), 3, async (g) => ({ kind: g.kind, text: await called(g.found[0]!.e, d) }));
  const shapes: Overlay[] = [
    { type: 'points', coordinates: shown.map((h) => h.e.position), colors: shown.map((h) => colorOf(h.kind)), icons: shown.map((h) => SIGNS[h.kind] ?? 'info'), color: '#e5484d', width: 24, outline: { color: '#ffffff', width: 1.5 }, order: 22 },
    { type: 'points', coordinates: [p.at], color: '#2563eb', width: 14, outline: { color: '#ffffff', width: 3 }, order: 23 },
  ];
  return {
    answer: {
      title: n ? w.news.some(p.name, w.time(q.days), f.n(n)) : w.news.none(p.name, w.time(q.days)),
      text: [seen.some((g) => g.kind === 'fire' && g.found.length) && w.news.fires, missing.length > 0 && w.news.missing(missing.join(', ')), w.news.limits].filter(Boolean).join(' '),
      rows: groups.map((g) => {
        const [first] = g.found;
        const name = w.kinds[g.kind];
        if (!known(g.kind)) return { name, value: w.unknown };
        if (!first) return { name, value: w.nobody };
        // A mark that stands for several at one point has no card of its own.
        const open = first.e.source ? { run: () => showEvent(first.e) } : { place: spot(name, first.e.position) };
        return { name, value: `${f.n(g.found.length)} · ${top.find((x) => x.kind === g.kind)!.text}, ${dayTime(d.lang, first.e.at || Date.now())}`, ...open };
      }),
      note: `${loaded.map((s) => nameOf(s.names, d.lang, s.id)).join(', ')}. ${q.km === null ? w.news.how : `${w.within(f.far(q.km * 1000))}.`} ${w.straight}`,
      how: { sources: loaded.map((s) => ({ name: nameOf(s.names, d.lang, s.id) })), method: w.news.how, limits: w.news.limits },
      view: () => createElement(Drawn, { shapes }),
    },
    see: { points: n ? [p.at, ...shown.map((h) => h.e.position)] : ring(p.at, 50, 8), most: 10 },
  };
}

// ------------------------------------------------------------------ within --
interface Found {
  name: string;
  at: LngLat;
  km: number;
}
const THINGS = { schools: ['education:school', 'school'], kindergartens: ['education:kindergarten', 'kindergarten'], hospitals: ['health:hospital', 'hospital'], stations: ['city:fire_station', 'fire_station'], police: ['city:police', 'police'] } as const;
type Thing = keyof typeof THINGS;
/** A layer may be asked for once: its categories go together. */
const layersOf = (kinds: readonly Thing[]) => {
  const by = new Map<string, string[]>();
  for (const k of kinds) {
    const [layer, category] = THINGS[k][0].split(':') as [string, string];
    by.set(layer, [...(by.get(layer) ?? []), category]);
  }
  return [...by].map(([layer, list]) => `${layer}:${list.join('+')}`);
};
/** Objects of the map in a square; `whole`: the server had room for all of them. */
async function thingsIn(bbox: Bounds, kinds: readonly Thing[], from: LngLat, d: Doing, depth = 0): Promise<{ all: Partial<Record<Thing, Found[]>>; whole: boolean }> {
  for (let i = 0; ; i++) {
    const got = Object.values(await calmly(() => getMarks({ dataset: dataset(), layers: layersOf(kinds), bbox, zoom: 17, among: 1, beside: [], q: '', lang: d.lang }, d.signal), d.signal));
    // A country that is asked about for the first time is still being prepared.
    if (got.some((l) => l.partial) && i < 8) {
      await new Promise((r) => setTimeout(r, 1000));
      d.signal.throwIfAborted();
      continue;
    }
    const all = Object.fromEntries(kinds.map((k) => [k, got.flatMap((l) => l.marks).filter((m) => m.category === THINGS[k][1]).map((m) => ({ name: m.name, at: m.at, km: haversine(from, m.at) / 1000 })).sort((a, b) => a.km - b.km)]));
    if (depth < 3 && got.some((l) => l.truncated)) {
      // More than the server gives at once, as in Tokyo: by quarters.
      const [x, y] = [(bbox[0] + bbox[2]) / 2, (bbox[1] + bbox[3]) / 2];
      const quarters: Bounds[] = [[bbox[0], bbox[1], x, y], [x, bbox[1], bbox[2], y], [bbox[0], y, x, bbox[3]], [x, y, bbox[2], bbox[3]]];
      const parts = await each(quarters, 2, (q) => thingsIn(q, kinds, from, d, depth + 1));
      const joined = kinds.map((k) => {
        const seen = new Map(parts.flatMap((p) => p.all[k]!).map((x) => [`${x.name} ${x.at}`, x]));
        return [k, [...seen.values()].sort((a, b) => a.km - b.km)];
      });
      return { all: Object.fromEntries(joined), whole: parts.every((p) => p.whole) };
    }
    return { all, whole: !got.some((l) => l.partial || l.truncated) };
  }
}
interface Cells {
  centres: LngLat[];
  own: number[];
}
/** People by the cells of the grid, square by square as large as the server counts at once. `null`: this server has none. */
async function peopleIn([w, s, e, n]: Bounds, d: Doing): Promise<Cells | null> {
  const lean = Math.cos((((s + n) / 2) * Math.PI) / 180);
  const [nx, ny] = [Math.ceil(((e - w) * lean) / 0.7), Math.ceil((n - s) / 0.7)];
  const boxes = Array.from({ length: nx * ny }, (_, i): Bounds => {
    const [x, y] = [i % nx, Math.floor(i / nx)];
    return [w + ((e - w) * x) / nx, s + ((n - s) * y) / ny, w + ((e - w) * (x + 1)) / nx, s + ((n - s) * (y + 1)) / ny];
  });
  const body = (bbox: Bounds) => ({ dataset: dataset(), bbox, radius: 200, groups: [{ id: 'x', layers: [{ id: 'health', categories: ['hospital'] }] }] });
  const seen = new Set<string>();
  const out: Cells = { centres: [], own: [] };
  try {
    for (const got of await each(boxes, 3, (b) => calmly(() => api<Cells & { cells: string[] }>('/analytics/sites', { method: 'POST', body: body(b), signal: d.signal }), d.signal)))
      got.cells.forEach((id, i) => {
        if (seen.has(id)) return;
        seen.add(id);
        out.centres.push(got.centres[i]!);
        out.own.push(got.own[i]!);
      });
  } catch (e) {
    if (isAbort(e) || !(e instanceof ApiError)) throw e;
    return null;
  }
  return out;
}
/** Two digits are what a model of the population is good for. */
const round = (v: number) => (v < 100 ? Math.round(v) : Number(v.toPrecision(2)));
const peopleWithin = async (at: LngLat, km: number, d: Doing) => {
  const c = await peopleIn(squareAround(at, km * 2), d);
  return c && round(c.centres.reduce((s, p, i) => s + (haversine(at, p) <= km * 1000 ? c.own[i]! : 0), 0));
};

async function who(q: Ask<'who'>, d: Doing): Promise<Told> {
  const w = riskDict[d.lang];
  const f = words(d.lang);
  const { place, event } = await eventFor(q.where, q.kind, d);
  if (!event && (!q.where || !place)) return { answer: { title: w.who.none, text: w.who.noneText } };
  const at = event?.position ?? place!.at;
  const name = event ? await called(event, d) : place!.name;
  const km = Math.min(MOST, q.km ?? (event ? reach(event.kind, event.value) : q.kind ? reach(q.kind, null) : 10));
  const kinds = ['schools', 'kindergartens', 'hospitals', 'stations'] as const;
  const [people, things] = await Promise.all([peopleWithin(at, km, d), thingsIn(squareAround(at, km * 2), kinds, at, d)]);
  const inside = Object.fromEntries(kinds.map((k) => [k, (things.all[k] ?? []).filter((x) => x.km <= km)])) as Record<(typeof kinds)[number], Found[]>;
  const count = (k: (typeof kinds)[number]) => `${things.whole ? '' : '≥ '}${f.n(inside[k].length)}`;
  const color = event ? colorOf(event.kind) : '#e5484d';
  const marks = [...inside.schools.map((x) => ({ x, icon: 'school', c: '#2f7de1' })), ...inside.hospitals.map((x) => ({ x, icon: 'hospital', c: '#e5484d' }))].filter((_, i, all) => i % Math.ceil(all.length / 700) === 0);
  const shapes: Overlay[] = [
    circle(at, km, color), ...(event ? [pin(at, event.kind)] : []),
    ...(marks.length ? [{ type: 'points', coordinates: marks.map((m) => m.x.at), colors: marks.map((m) => m.c), icons: marks.map((m) => m.icon), color: '#2f7de1', width: marks.length > 80 ? 14 : 22, outline: { color: '#ffffff', width: 1.5 }, order: 20 } satisfies Overlay] : []),
  ];
  const far = (x: Found) => f.far(x.km * 1000);
  return {
    answer: {
      title: people === null ? w.who.titleUnknown(name, f.far(km * 1000)) : w.who.title(name, f.n(people), f.far(km * 1000)),
      text: [event && place && haversine(place.at, event.position) > 1000 && `${w.from(f.far(haversine(place.at, event.position)), place.name)}.`, !event && w.who.supposed, (event || q.km !== null) && w.who.zone(f.far(km * 1000), q.km !== null), q.km !== null && q.km > MOST && w.who.most, w.who.limits].filter(Boolean).join(' '),
      rows: [
        { name: w.who.people, value: people === null ? w.unknown : `≈ ${f.n(people)}` },
        ...kinds.map((k) => ({ name: w.who[k], value: count(k) })),
        ...inside.hospitals.slice(0, 5).map((x) => ({ name: x.name || w.help.hospital, value: far(x), place: spot(x.name || w.help.hospital, x.at, 1) })),
      ],
      note: `Kontur, © OpenStreetMap${event ? `, ${sourceOf(event, d)}. ${dayTime(d.lang, event.at || Date.now())}` : ''}`,
      how: { sources: [{ name: 'Kontur Population' }, { name: 'OpenStreetMap' }, ...(event ? [{ name: sourceOf(event, d), at: event.at || undefined }] : [])], method: w.who.how, limits: `${w.who.zone(f.far(km * 1000), q.km !== null)} ${w.who.limits}` },
      view: () => createElement(Drawn, { shapes, keys: marks.length ? [{ color: '#2f7de1', name: w.who.marks.schools }, { color: '#e5484d', name: w.who.marks.hospitals }] : [] }),
    },
    see: { points: ring(at, km, 16) },
  };
}

// ------------------------------------------------------------------- smoke --
const HOURS = 24;
async function smoke(q: Ask<'smoke'>, d: Doing): Promise<Told> {
  const w = riskDict[d.lang];
  const f = words(d.lang);
  const { place, event } = await eventFor(q.where, 'fire', d);
  // A place that was named with a fire near it: the fire smokes, not the town.
  const from = event?.position ?? place!.at;
  const name = event ? await called(event, d) : place!.name;
  const start = Date.now();
  const way: Drift[] = [];
  let made: number | undefined;
  for (let h = 0; h < HOURS; h += 6) {
    const here = way.at(-1)?.position ?? from;
    const got = await forecastAt(here, d.signal);
    const wind = (got?.times ?? []).flatMap((x): Wind[] => (x.values.wind?.from != null ? [{ at: x.at, speed: x.values.wind.value, from: x.values.wind.from }] : []));
    made ??= got?.issued ?? undefined;
    const part = drift(here, start + h * HOUR, 6, (at) => windAt(wind, at), from);
    way.push(...part);
    if (part.length < 6) break;
  }
  const last = way.at(-1);
  if (!last) throw new NoData();
  const steps = way.filter((_, i) => i % 6 === 5 || i === way.length - 1);
  const towns = await each(steps, 4, (s) => nearestSettlement(s.position, d.lang, dataset(), d.signal).then((h) => (h?.name && h.distance! < 25_000 ? h.name : ''), () => ''));
  const side = (x: Drift) => TOWARDS[d.lang][Math.round(x.to / 45) % 8]!;
  const mean = way.reduce((s, x) => s + x.speed, 0) / way.length;
  const calm = mean < STILL;
  const area = plume(from, way);
  const shapes: Overlay[] = calm
    ? [circle(from, Math.max(5, last.km), '#b06a2c', 0.2), pin(from, 'fire')]
    : [
        { type: 'fill', coordinates: [area], color: '#b06a2c', opacity: 0.28, outline: { color: '#b06a2c', width: 1.5 }, order: 16 },
        { type: 'line', coordinates: [from, ...way.map((x) => x.position)], color: '#ffffff', width: 3, outline: { color: '#7a4517', width: 2 }, order: 18 },
        { type: 'points', coordinates: steps.map((s) => s.position), color: '#7a4517', width: 14, outline: { color: '#ffffff', width: 2 }, order: 20 },
        pin(from, 'fire'),
      ];
  const hour = (x: Drift) => f.n(Math.round((x.at - start) / HOUR));
  return {
    answer: {
      title: calm ? w.smoke.still : way.length < HOURS ? w.smoke.short(side(last), f.far(last.km * 1000), hour(last)) : w.smoke.title(side(last), f.far(last.km * 1000)),
      text: `${event ? w.smoke.source(name) : w.smoke.supposed(name)} ${w.smoke.text}`,
      rows: steps.map((s, i) => ({ name: w.smoke.row(hour(s)), value: [w.smoke.value(side(s), f.far(s.km * 1000), f.of(s.speed, 'm/s', s.speed < 3 ? 1 : 0)), towns[i] && w.smoke.town(towns[i])].filter(Boolean).join(', '), place: spot(towns[i] || w.smoke.row(hour(s)), s.position, 10) })),
      note: `ECMWF${made ? `, ${dayTime(d.lang, made)}` : ''}. ${w.smoke.limits}`,
      how: { sources: [{ name: 'ECMWF', at: made }], method: `${w.smoke.how} (±${SPREAD}°)`, steps: steps.map((s) => ({ name: w.smoke.row(hour(s)), value: `${f.of(s.speed, 'm/s', 1)} → ${f.n(s.to)}°` })), limits: w.smoke.limits },
      view: () => createElement(Drawn, { shapes, keys: [{ color: '#b06a2c', name: w.smoke.area }] }),
    },
    see: { points: calm ? ring(from, 20, 8) : area, most: 11 },
  };
}

// ------------------------------------------------------------------- flood --
const [GRID, SIDE] = [96, 8];
const DEPTHS = [{ to: 1, color: '#8fc1f5' }, { to: 2, color: '#3f8ae0' }, { to: Infinity, color: '#1d4fa3' }];
/** Water of the map under every cell: the picture knows the shapes of lakes and rivers that no list of the server gives. */
async function waterOf(d: Doing, box: Bounds, cells: readonly LngLat[]): Promise<{ water: boolean[]; lines: boolean[] }> {
  const { width, height } = mapArea();
  const center: LngLat = [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2];
  const zoom = Math.min(14, zoomFor(box, width * 0.92, height * 0.92));
  d.map.setOverlay('nano-drawn-0', null);
  d.map.jumpTo({ center, zoom, pitch: 0, bearing: 0 });
  await new Promise<void>((ok) => {
    const end = () => (off(), clearTimeout(late), ok());
    const off = d.map.on('idle', end);
    const late = setTimeout(end, 9000);
    d.signal.addEventListener('abort', end, { once: true });
  });
  d.signal.throwIfAborted();
  const found = cells.map((c) => d.map.queryFeatures(d.map.project(c), 0).map((x) => x.layer));
  return { water: found.map((x) => x.includes('water')), lines: found.map((x) => x.includes('waterway')) };
}
async function rising(q: Ask<'flood'>, d: Doing): Promise<Told> {
  const w = riskDict[d.lang];
  const f = words(d.lang);
  const p = await placeOr(q.where, d);
  const box = squareAround(p.at, SIDE);
  const [west, south, east, north] = box;
  const [dx, dy] = [(east - west) / GRID, (north - south) / GRID];
  const cells = Array.from({ length: GRID * GRID }, (_, i): LngLat => [west + ((i % GRID) + 0.5) * dx, north - (Math.floor(i / GRID) + 0.5) * dy]);
  await d.tour([], null);
  const [heights, wet] = await Promise.all([
    each(Array.from({ length: Math.ceil(cells.length / 512) }, (_, i) => cells.slice(i * 512, (i + 1) * 512)), 4, (part) => calmly(() => getElevations(part, dataset(), d.signal), d.signal)).then((x) => x.flat(), (e: unknown) => {
      if (isAbort(e) || !(e instanceof ApiError)) throw e;
      return [];
    }),
    waterOf(d, box, cells),
  ]);
  const see = { points: ring(p.at, SIDE / 2, 8), most: 14 };
  if (heights.filter((h) => h !== null).length < cells.length / 2) return { answer: { title: w.flood.noRelief, text: '' }, see };
  // A small river is only a line; beside a large one the lines are ditches, which do not rise by metres.
  const large = largeWater({ w: GRID, h: GRID, water: wet.water });
  const water = large.some(Boolean) ? large : largeWater({ w: GRID, h: GRID, water: wet.lines });
  if (!water.some(Boolean)) return { answer: { title: w.flood.noWater(p.name), text: w.flood.noWaterText }, see };
  const got = flood({ w: GRID, h: GRID, heights, water }, q.rise);
  const below = flood({ w: GRID, h: GRID, heights, water }, 0).cells;
  const step = (SIDE * 1000) / GRID;
  const side = f.far(SIDE * 1000);
  const how: Answer['how'] = { sources: [{ name: 'Copernicus DEM' }, { name: 'OpenStreetMap' }, { name: 'Kontur Population' }], method: w.flood.how(f.of(step, 'm')), limits: `${w.flood.limits} ${w.flood.edge}` };
  const rise = f.of(q.rise, 'm', 1);
  if (!got.cells) return { answer: { title: w.flood.none(p.name, rise), text: `${w.flood.text} ${w.flood.limits}`, note: `${w.flood.square(side)}. ${w.flood.how(f.of(step, 'm'))}`, how }, see };
  const km2 = (n: number) => `${f.n((n * step * step) / 1e6, 1)} ${t().units.km}²`;
  const at = ([lon, lat]: LngLat) => Math.floor((north - lat) / dy) * GRID + Math.floor((lon - west) / dx);
  const inBox = ([lon, lat]: LngLat) => lon > west && lon < east && lat > south && lat < north;
  const [people, things] = await Promise.all([peopleIn(box, d), thingsIn(box, ['schools', 'hospitals'], p.at, d)]);
  // A cell of the grid of people is many times larger than ours: of its people counts the share of its ground that is covered.
  const reachCells = Math.round(200 / step);
  const share = (c: LngLat) => {
    const [cx, cy] = [Math.floor((c[0] - west) / dx), Math.floor((north - c[1]) / dy)];
    let [n, all] = [0, 0];
    for (let y = Math.max(0, cy - reachCells); y <= Math.min(GRID - 1, cy + reachCells); y++)
      for (let x = Math.max(0, cx - reachCells); x <= Math.min(GRID - 1, cx + reachCells); x++) {
        if (water[y * GRID + x]) continue;
        all++;
        if (got.depth[y * GRID + x] !== null) n++;
      }
    return all ? n / all : 0;
  };
  const living = people && round(people.centres.reduce((s, c, i) => s + (inBox(c) ? people.own[i]! * share(c) : 0), 0));
  const covered = (k: 'schools' | 'hospitals') => things.all[k]!.filter((x) => inBox(x.at) && got.depth[at(x.at)] !== null);
  const [schools, hospitals] = [covered('schools'), covered('hospitals')];
  const cover = (from: number, to: number) => strips({ w: GRID, h: GRID }, (i) => got.depth[i] !== null && got.depth[i]! >= from && got.depth[i]! < to).map(({ y, from: a, to: b }): LngLat[][] => {
    const [l, r, top, bottom] = [west + a * dx, west + b * dx, north - y * dy, north - (y + 1) * dy];
    return [[[l, top], [r, top], [r, bottom], [l, bottom], [l, top]]];
  });
  const parts = DEPTHS.map((x, i) => ({ ...x, name: [w.flood.shallow, w.flood.middle, w.flood.deeper][i]!, areas: cover(i ? DEPTHS[i - 1]!.to : 0, x.to) })).filter((x) => x.areas.length);
  const deep = got.depth.filter((v) => v !== null && v >= 2).length;
  const spots = [...[...schools.map((x) => ({ x, icon: 'school' })), ...hospitals.map((x) => ({ x, icon: 'hospital' }))]].sort((a, b) => got.depth[at(b.x.at)]! - got.depth[at(a.x.at)]!);
  const shapes: Overlay[] = [
    ...parts.map((x): Overlay => ({ type: 'fill', coordinates: x.areas, color: x.color, opacity: 0.6, order: 16 })),
    { type: 'line', coordinates: [[west, north], [east, north], [east, south], [west, south], [west, north]], color: '#1d4fa3', width: 1.5, order: 17 },
    ...(spots.length ? [{ type: 'points', coordinates: spots.map((s) => s.x.at), icons: spots.map((s) => s.icon), color: '#e5484d', width: 22, outline: { color: '#ffffff', width: 1.5 }, order: 22 } satisfies Overlay] : []),
  ];
  return {
    answer: {
      title: w.flood.title(p.name, rise, km2(got.cells)), text: `${w.flood.text} ${w.flood.limits}`,
      rows: [
        { name: w.flood.people, value: living === null ? w.unknown : `≈ ${f.n(living)}` }, { name: w.flood.schools, value: f.n(schools.length) }, { name: w.flood.hospitals, value: f.n(hospitals.length) }, ...(deep * step * step > 5e4 ? [{ name: w.flood.deep, value: km2(deep) }] : []), ...(below * step * step > 5e4 ? [{ name: w.flood.below, value: km2(below) }] : []),
        ...spots.slice(0, 8).map(({ x, icon }) => ({ name: x.name || (icon === 'school' ? w.who.school : w.help.hospital), value: f.of(got.depth[at(x.at)]!, 'm', 1), place: spot(x.name, x.at, 1) })),
      ],
      note: `Copernicus DEM, Kontur, © OpenStreetMap. ${w.flood.square(side)}, ${w.flood.how(f.of(step, 'm'))}`, how,
      view: () => createElement(Drawn, { shapes, keys: parts.map((x) => ({ color: x.color, name: x.name })) }),
    },
    see,
  };
}

// -------------------------------------------------------------------- help --
async function help(q: Ask<'help'>, d: Doing): Promise<Told> {
  const w = riskDict[d.lang];
  const f = words(d.lang);
  const p = await placeOr(q.where, d);
  const kinds = { hospitals: 4, stations: 3, police: 2 } as const;
  let got: Awaited<ReturnType<typeof thingsIn>>['all'] = {};
  // Wider only when there is little near: a town has hundreds of them.
  for (const km of [6, 20, 50]) {
    const { all } = await thingsIn(squareAround(p.at, km * 2), ['hospitals', 'stations', 'police'], p.at, d);
    got = Object.fromEntries(Object.entries(all).map(([k, v]) => [k, v.filter((x) => x.km <= km)]));
    if (got.hospitals!.length >= 2 && got.stations!.length) break;
  }
  const names = { hospitals: w.help.hospital, stations: w.help.fire, police: w.help.police };
  const look = { hospitals: ['hospital', '#e5484d'], stations: ['fire', '#f2762e'], police: ['police', '#2f7de1'] } as const;
  const list = (Object.keys(kinds) as (keyof typeof kinds)[]).flatMap((k) => got[k]!.slice(0, kinds[k]).map((x) => ({ k, x })));
  const [first] = got.hospitals!;
  const shapes: Overlay[] = [
    ...(list.length ? [{ type: 'points', coordinates: list.map((l) => l.x.at), colors: list.map((l) => look[l.k][1]), icons: list.map((l) => look[l.k][0]), color: '#e5484d', width: 28, outline: { color: '#ffffff', width: 2 }, order: 22 } satisfies Overlay] : []),
    { type: 'points', coordinates: [p.at], color: '#2563eb', width: 14, outline: { color: '#ffffff', width: 3 }, order: 23 },
  ];
  return {
    answer: {
      title: first ? w.help.title(p.name, first.name || w.help.hospital.toLocaleLowerCase(d.lang), f.far(first.km * 1000)) : w.help.none(p.name),
      text: `${w.help.shelter} ${w.help.call}`,
      rows: list.map(({ k, x }) => ({ name: x.name && x.name !== names[k] ? `${names[k]}: ${x.name}` : names[k], value: f.far(x.km * 1000), place: spot(x.name || names[k], x.at, 1) })),
      note: w.help.note, how: { sources: [{ name: 'OpenStreetMap' }], limits: `${w.help.shelter} ${w.straight}` },
      view: () => createElement(Drawn, { shapes }),
    },
    see: { points: [p.at, ...list.map((l) => l.x.at)], most: 14 },
  };
}

// ------------------------------------------------------------------- leave --
/** Metres of a road that lie in the circle, and how near it comes to the middle, km. */
export function through(line: readonly LngLat[], at: LngLat, km: number): { inside: number; nearest: number } {
  let [inside, nearest] = [0, Infinity];
  line.forEach((b, i) => {
    const a = line[i - 1] ?? b;
    const long = haversine(a, b);
    const n = Math.max(1, Math.ceil(long / 200));
    for (let k = 0; k < n; k++) {
      const m = far(at, [a[0] + ((b[0] - a[0]) * (k + 0.5)) / n, a[1] + ((b[1] - a[1]) * (k + 0.5)) / n]);
      nearest = Math.min(nearest, m);
      if (m < km) inside += long / n;
    }
  });
  return { inside, nearest };
}
async function leave(q: Ask<'leave'>, d: Doing): Promise<Told> {
  const w = riskDict[d.lang];
  const f = words(d.lang);
  const { place, event } = await eventFor(q.where, q.kind, d);
  const from = place ?? (await placeOr(null, d));
  const at = event?.position ?? from.at;
  const km = Math.min(MOST, q.km ?? (event ? reach(event.kind, event.value) : 0));
  const city = (): Place | null => {
    const near = CITIES.map((c) => ({ c, m: far(from.at, c.at) })).filter((x) => x.m > 20 && x.m < 1500 && far(at, x.c.at) > km * 1.2).sort((a, b) => a.m - b.m)[0];
    return near ? spot(near.c.names[d.lang], near.c.at, 10) : null;
  };
  const to = q.to ? await placeOr(q.to, d) : city();
  if (!to) throw new NoData();
  const starts = far(at, from.at);
  let large = false;
  const ask = async (areas: LngLat[][]): Promise<Route | null> => {
    try {
      const got = await getRoute({ profile: 'car', points: [from.at, to.at], alternatives: 0, lang: d.lang, avoid: [], ...(areas.length && { avoid_areas: areas }) }, dataset(), d.signal);
      return got.routes[0] ?? null;
    } catch (e) {
      if (isAbort(e) || !(e instanceof ApiError)) throw e;
      // Too many roads lie in it to close them all.
      if (e.code === 'bad_area') large = true;
      return null;
    }
  };
  // Who stands in the zone has to leave it first: then what lies nearer to the event than they do is kept out of.
  const zone = event ? (starts > km ? km * 1.02 : starts * 0.9) : 0;
  const areas = zone > 0.3 ? [ring(at, zone, 40)] : [];
  const route = (areas.length ? await ask(areas) : null) ?? (await ask([]));
  const name = event ? await called(event, d) : '';
  if (!route) return { answer: { title: w.leave.none(from.name), text: w.leave.limits }, places: [from, to], topic: null };
  const people = event ? await peopleWithin(at, km, d) : null;
  const met = event && through(route.geometry, at, km);
  const time = makeFormat(d.lang, t().units).duration(route.duration);
  const long = f.far(route.distance);
  const round = !!met && met.inside === 0;
  const said = !met ? w.leave.noEvent : round ? w.leave.clear(f.far(met.nearest * 1000)) : starts <= km ? w.leave.start(f.far(met.inside)) : (large ? w.leave.large : w.leave.inside)(f.far(met.inside));
  const s = w.leave.steps;
  const shapes: Overlay[] = [
    ...(event ? [circle(at, km, colorOf(event.kind), 0.2), pin(at, event.kind)] : []),
    { type: 'line', coordinates: route.geometry, color: '#2563eb', width: 6, outline: { color: '#ffffff', width: 2 }, order: 18 },
    { type: 'points', coordinates: [from.at, to.at], colors: ['#2563eb', '#2fb67c'], color: '#2563eb', width: 18, outline: { color: '#ffffff', width: 3 }, order: 23 },
  ];
  return {
    answer: {
      title: (round ? w.leave.title : w.leave.plain)(from.name, to.name, long, time),
      text: [said, !q.to && w.leave.chosen, w.leave.limits].filter(Boolean).join(' '),
      rows: [
        ...(event ? [{ name: s.danger, value: name, place: spot(name, at, km * 2) }, { name: s.zone, value: f.far(km * 1000) }, { name: s.people, value: people === null ? w.unknown : `≈ ${f.n(people)}` }] : []),
        { name: s.to, value: to.name, place: to }, { name: s.way, value: long }, { name: s.time, value: time },
      ],
      note: `© OpenStreetMap${event ? `, ${sourceOf(event, d)}` : ''}`,
      how: { sources: [{ name: 'OpenStreetMap' }, ...(event ? [{ name: sourceOf(event, d), at: event.at || undefined }] : [])], method: w.leave.how, limits: w.leave.limits },
      view: () => createElement(Drawn, { shapes, keys: event ? [{ color: colorOf(event.kind), name: w.leave.event }, { color: '#2563eb', name: w.leave.route }] : [] }),
    },
    see: { points: [...route.geometry, ...(event ? ring(at, km, 8) : [])] },
  };
}

// -------------------------------------------------------- on duty and drills --
const user = () => session.get().user;
const signIn = () => ({ label: t().menu.signIn, icon: LogIn, run: openAuth });
/** The end of these is not on the map: what was shown there stays. */
async function channels(d: Doing): Promise<Answer> {
  const w = riskDict[d.lang].channels;
  if (!user()) return { title: w.title, text: `${w.offText} ${w.signIn}`, actions: [signIn()] };
  const view = () => createElement(MailAddress);
  if (!isAdmin(user())) return { title: w.title, text: w.ask, view };
  const list = await api<{ name: string; enabled: boolean }[]>('/channels', { signal: d.signal });
  const on = list.filter((c) => c.enabled).length;
  return {
    title: on ? w.on(words(d.lang).n(on)) : w.off, text: on ? w.onText : w.offText, rows: list.map((c) => ({ name: c.name, value: w.is(c.enabled) })),
    view, actions: [{ label: w.setup, icon: Settings, run: () => go({ admin: 'channels' }) }],
  };
}
async function journal(d: Doing): Promise<Answer> {
  const w = riskDict[d.lang].journal;
  if (!user()) return { title: w.signIn, text: w.signInText, actions: [signIn()] };
  const list = await getJournal(30, d.signal);
  const all = { label: w.all, icon: ScrollText, run: () => (openCentre(), openTab('journal')) };
  if (!list.length) return { title: w.empty, text: w.emptyText, actions: [all] };
  return { title: w.title, text: w.count(words(d.lang).n(list.length)), rows: list.map((e) => ({ name: `${dayTime(d.lang, e.at)}, ${e.by}`, value: entryText(e, d.lang) })), actions: [all] };
}
async function note(q: Ask<'note'>, d: Doing): Promise<Answer> {
  const w = riskDict[d.lang].journal;
  if (!user()) return { title: w.signIn, text: w.signInText, actions: [signIn()] };
  if (!canEditLayers(user())) return { title: w.viewer, text: '' };
  const write = async (drill?: string): Promise<Answer> => {
    await writeDown(q.text, drill);
    return { ...(await journal(d)), title: w.added, text: q.text };
  };
  // An entry cannot be corrected: while a drill runs only a person knows which of the two it is of.
  const running = await loadDrills(d.signal);
  if (!running.length) return write();
  const { mark } = riskDict[d.lang].drill;
  const pick = (label: string, icon: typeof Siren, drill?: string) => ({ label, icon, run: () => void write(drill).then(d.answer, (e: unknown) => d.answer({ title: answersDict[d.lang].noData.title, text: e instanceof ApiError ? e.message : '' })) });
  return {
    title: w.which, text: `${w.whichText} «${q.text}»`, rows: running.length > 1 ? running.map((x) => ({ name: `${mark}. ${x.name}`, value: '', run: pick('', Siren, x.id).run })) : undefined,
    actions: [...(running.length === 1 ? [pick(mark, Siren, running[0]!.id)] : []), pick(w.real, PenLine)],
  };
}
async function drill(q: Ask<'drill'>, d: Doing): Promise<Told> {
  const w = riskDict[d.lang];
  if (!user()) return { answer: { title: w.journal.signIn, text: w.drill.viewer, actions: [signIn()] } };
  if (!canEditLayers(user())) return { answer: { title: w.drill.viewer, text: w.drill.viewerText } };
  const p = await placeOr(q.where, d);
  if (p.land) return { answer: { title: w.drill.where, text: w.drill.whereText } };
  const f = words(d.lang);
  const km = q.km ?? reach(q.kind, q.magnitude);
  const what = [w.one[q.kind], q.magnitude !== null && w.drill.magnitude(f.n(q.magnitude, 1))].filter(Boolean).join(', ');
  const start = async () => {
    try {
      const made = await startDrill({ name: `${what}, ${p.name}`, kind: q.kind, position: p.at, km });
      d.answer({ title: w.drill.started(p.name), text: `${w.drill.banner} ${w.drill.startedText}`, actions: made ? [stopping(d, made)] : [] });
    } catch (e) {
      d.answer({ title: answersDict[d.lang].noData.title, text: e instanceof ApiError ? e.message : '' });
    }
  };
  return {
    answer: { title: w.drill.check(what, p.name), text: w.drill.checkText, rows: [{ name: w.drill.radius, value: f.far(km * 1000) }], actions: [{ label: w.drill.start, icon: Siren, run: () => void start() }], view: () => createElement(Drawn, { shapes: [circle(p.at, km, '#8a8f98', 0.2)] }) },
    see: { points: ring(p.at, km, 8) },
  };
}
const stopping = (d: Doing, x: Drill) => ({ label: riskDict[d.lang].drill.stop, icon: Square, run: () => void end(d, x) });
async function end(d: Doing, x: Drill) {
  const w = riskDict[d.lang];
  try {
    await endDrill(x.id);
    d.answer({ title: w.drill.ended, text: x.name, actions: [{ label: w.journal.title, icon: ListChecks, run: () => (openCentre(), openTab('journal')) }] });
  } catch (e) {
    d.answer({ title: answersDict[d.lang].noData.title, text: e instanceof ApiError ? e.message : '' });
  }
}
async function drillEnd(d: Doing): Promise<Answer> {
  const w = riskDict[d.lang];
  if (!user()) return { title: w.journal.signIn, text: w.drill.viewer, actions: [signIn()] };
  const list = await loadDrills(d.signal);
  const [first] = list;
  if (!first) return { title: w.drill.none, text: '' };
  const editor = canEditLayers(user());
  return { title: w.drill.running(words(d.lang).n(list.length)), text: editor ? first.name : w.drill.viewer, rows: list.map((x) => ({ name: x.name, value: w.drill.by(x.by, dayTime(d.lang, x.started)), ...(editor && list.length > 1 && { run: () => void end(d, x) }) })), actions: editor && list.length === 1 ? [stopping(d, first)] : [] };
}

/** Beside the map, and the camera stays where it is. */
const plainly = (make: Promise<Answer>) => make.then((answer): Told => ({ answer }));
export const carry = (d: Doing, q: RiskAsk) =>
  tell(d, () => {
    switch (q.is) {
      case 'news': return news(q, d);
      case 'who': return who(q, d);
      case 'smoke': return smoke(q, d);
      case 'flood': return rising(q, d);
      case 'help': return help(q, d);
      case 'leave': return leave(q, d);
      case 'channels': return plainly(channels(d));
      case 'journal': return plainly(journal(d));
      case 'note': return plainly(note(q, d));
      case 'drill': return drill(q, d);
      case 'drill-end': return plainly(drillEnd(d));
      case 'weather-all': throw new NoData();
    }
  });
