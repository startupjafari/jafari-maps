import type { LngLat, Shot } from '@jafari/maps';
import { FileDown, FileText, Route as RouteIcon } from 'lucide-react';
import { createElement } from 'react';
import { toast } from '@jafari/maps-ui';
import { t } from '../../i18n';
import { dayDict } from '../../i18n/nano-day';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { unitName } from '../../i18n/units';
import { ApiError, isAbort, type Profile } from '../../lib/api';
import type { PointForecast } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { boundsOf, centreFor, haversine, zoomFor } from '../../lib/geo';
import { isPhone } from '../../lib/media';
import { go, MAX_POINTS } from '../../lib/nav';
import { download } from '../../lib/share';
import { mapArea } from '../../map/controller';
import { setLabel } from '../route/store';
import { lastRound } from './day-last';
import type { DayAsk } from './day-words';
import DayView from './DayView';
import { eachOf, type Point, pointsOf } from './day-find';
import { clockAt, type Leg, nights, timesOf, USUAL, type Visit, windowOf, zoneAt } from './day-plan';
import { matrixOf, MOST, order, wayOf } from './day-roads';
import { forecastAt, nearestHour, type Place, squareAround } from './facts';
import { hoursOf, judge, outlook, type Rank } from './judge';
import { toCsv } from './own-table';
import { taken } from './room';
import { catalogStore } from '../layers/store';
import { closeNano, heading, near } from './show';
import { nano } from './store';
import type { Answer, Doing } from './turns';

export interface Weather {
  temperature: number;
  gusts: number;
  rain: number;
  rank: Rank;
}
export interface Row extends Visit {
  point: Point;
  weather: Weather | null;
}
/** Everything that is told of a round, on the screen and in the files. */
export interface Round {
  rows: Row[];
  /** The way back to the first place. */
  home: { leg: Leg; at: number } | null;
  /** No time is left for these. */
  later: Point[];
  line: LngLat[];
  distance: number;
  drive: number;
  zone: number;
  from: number;
  profile: Profile;
}
/** Which forecast there is the catalogue tells, and right after the start it is still on its way. */
function catalogued(): Promise<void> {
  return new Promise((done) => {
    const { catalog, error } = catalogStore.get();
    if (catalog || error) return done();
    const off = catalogStore.subscribe(() => (off(), done()));
  });
}

export function weatherIn(f: PointForecast | null, at: number): Weather | null {
  const hour = f && nearestHour(hoursOf(f), at);
  const o = hour && outlook([hour]);
  if (!o) return null;
  const rank = judge({ quakes: null, fires: null, volcanoes: null, storms: null, air: null, weather: o }).findings[0]!.rank;
  return { temperature: o.max, gusts: o.gusts, rain: o.rain, rank };
}

export const fileName = (r: Round, word: string) => `${word} ${new Date(r.from + r.zone * 3_600_000).toISOString().slice(0, 10)}`;

/** Over the whole way, low along it from stop to stop, and up again. */
function flight(stops: readonly LngLat[], whole: Shot, lon: number, metres: number): Shot[] {
  const low = Math.min(13.5, Math.max(8, 15.5 - Math.log2(Math.max(1, metres / 1000 / Math.max(1, stops.length - 1)))));
  // With many stops not all of them are flown over: the show would be long.
  const most = 9;
  const some = stops.length <= most ? stops : Array.from({ length: most }, (_, i) => stops[Math.round((i * (stops.length - 1)) / (most - 1))]!);
  let turn = heading(some[0]!, some[1] ?? some[0]!);
  return [
    { ...whole, pitch: 20, ms: 2200 },
    ...some.map((p, i): Shot => {
      const next = heading(some[Math.max(0, i - 1)]!, some[Math.min(some.length - 1, i + 1)]!);
      turn += (((next - turn + 540) % 360) + 360) % 360 - 180;
      return { center: near(p, lon), zoom: low, pitch: 52, bearing: turn, ms: i ? 1900 : 2300 };
    }),
    { ...whole, ms: 2400 },
  ];
}

/** The whole way beside the words. */
export function frameOf(points: readonly LngLat[]): Shot | null {
  const box = boundsOf(points);
  if (!box) return null;
  const { width, height } = mapArea();
  // A pin stands 52 px above its place, and the bars above and the line below must not cover it.
  const [side, top] = isPhone() ? [44, 96] : [90, 136];
  const zoom = Math.max(1, Math.min(14, zoomFor(box, Math.max(120, width - taken.left - 2 * side), Math.max(120, height - taken.bottom - 2 * top))));
  return { center: centreFor([(box[0] + box[2]) / 2, (box[1] + box[3]) / 2], zoom, 0, [0, 0]), zoom, pitch: 0, bearing: 0 };
}

const placeOf = (p: Point): Place => ({ name: p.name, at: p.at, class: 'place', bounds: squareAround(p.at, 1.2), land: null });

export async function carry(d: Doing, ask: DayAsk) {
  const w = dayDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const dataset = datasets.get().current;
  const own = ask.from === 'table';
  const names = (list: readonly string[]) => (list.length > 6 ? `${list.slice(0, 5).join(', ')} +${list.length - 5}` : list.join(', '));
  const tell = (a: Pick<Answer, 'title' | 'text'>) => d.answer({ ...a, own });
  const found = await pointsOf(ask, d);
  if (d.signal.aborted) return;
  if (typeof found === 'string') return tell(w[found]);
  // The start is the first of the points, whether it is one to visit or not.
  const { start, lost } = found;
  const visits = start ? found.list.filter((p) => p !== start) : found.list;
  const points = start ? [start, ...visits] : visits;
  const missing = lost.length ? [w.lost(names(lost))] : [];
  if (points.length > MOST) return tell(w.many(num(d.lang, points.length), num(d.lang, MOST)));
  if (points.length < 2) return tell({ title: w.need.title, text: [w.few, ...missing].join(' ') });
  if (!dataset) return tell(w.noRoads);

  await d.tour([], null);
  nano.set({ phase: 'looking' });
  const forecasts = catalogued().then(() => eachOf(points, (p) => forecastAt(p.at, d.signal)));
  forecasts.catch(() => {});
  const now = Date.now();
  const { hours: zone, guessed } = zoneAt(points[0]!.at, now);
  const span = windowOf(ask, now, zone);
  const stay = ask.stay ?? USUAL.stay;
  const idle = start !== null;
  let round: Round;
  let out: Point[];
  let cut: Point[];
  let days = false;
  const far: { p: Point; m: number }[] = [];
  try {
    const m = await matrixOf(points.map((p) => p.at), ask.profile, d.lang, dataset.id, d.signal);
    const onRoad = points.map((_, i) => i).filter((i) => m.waypoints[i]);
    out = points.filter((_, i) => !m.waypoints[i]);
    onRoad.forEach((i) => m.waypoints[i]!.distance > 500 && far.push({ p: points[i]!, m: m.waypoints[i]!.distance }));
    if (onRoad.length < 2) return tell({ title: w.noRoads.title, text: [w.noRoad(names(out.map((p) => p.name))), ...missing].join(' ') });
    const times = onRoad.map((a) => onRoad.map((b) => (a === b ? 0 : m.durations[a]![b]!)));
    const fixed = start && onRoad[0] === 0 ? 0 : null;
    const trip = { times, start: fixed, idle, back: ask.back, stay: stay * 60, most: (span.to - span.from) / 1000 };
    let v = await order(trip, d.signal);
    // Not even two of them in a day: then all of them, however long it takes.
    if (v.order.length < 2 + (fixed === null ? 0 : 1) && v.left.length) [v, days] = [await order({ ...trip, most: Infinity }, d.signal), true];
    if (d.signal.aborted) return;
    const at = (i: number) => points[onRoad[i]!]!;
    cut = v.cut.map(at);
    if (v.order.length < 2) return tell({ title: w.noRoads.title, text: [w.noWay(names(cut.map((p) => p.name))), ...missing].join(' ') });
    const way = v.order.map(at);
    const r = await wayOf([...way, ...(ask.back ? [way[0]!] : [])].map((p) => p.at), ask.profile, d.lang, dataset.id, d.signal);
    const forecast = new Map((await Promise.race([forecasts, new Promise<null[]>((ok) => setTimeout(() => ok([]), 4000))]).catch(() => [])).map((x, i) => [points[i]!, x]));
    if (d.signal.aborted) return;
    const visited = timesOf(way.map((_, i) => i), r.legs, span.from, stay, idle && fixed === 0);
    const home = ask.back ? r.legs.at(-1)! : null;
    round = {
      rows: visited.map((x) => ({ ...x, point: way[x.place]!, weather: weatherIn(forecast.get(way[x.place]!) ?? null, x.arrive) })),
      home: home && { leg: home, at: visited.at(-1)!.leave + Math.ceil(home.duration / 60) * 60_000 },
      later: v.left.map(at),
      line: r.line,
      distance: r.legs.reduce((s, l) => s + l.distance, 0),
      drive: r.legs.reduce((s, l) => s + l.duration, 0),
      zone, from: span.from, profile: ask.profile,
    };
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    if (!(e instanceof ApiError)) throw e;
    return tell(e.status >= 500 || e.status === 429 || e.code === 'offline' ? w.busy : w.noRoads);
  }

  const { rows, home, later } = round;
  const clock = (at: number) => {
    const n = nights(round.from, at, zone);
    return n ? w.nextDay(clockAt(at, zone), n) : clockAt(at, zone);
  };
  const first = rows[0]!;
  const last = rows.at(-1)!;
  const drives = ask.profile === 'car' || ask.profile === 'truck';
  const count = rows.length - (idle ? 1 : 0);
  const all = count + later.length;
  const whole = (home?.at ?? last.leave) - round.from;
  const date = new Date(round.from + zone * 3_600_000);
  const day = span.ahead < 2 ? (span.ahead ? w.day.tomorrow : w.day.today) : new Intl.DateTimeFormat(d.lang === 'kk' ? 'ru' : d.lang, { day: 'numeric', month: d.lang === 'kk' ? '2-digit' : 'long', timeZone: 'UTC' }).format(date);
  const each = f.duration(stay * 60);
  const bad = rows.filter((r) => r.weather && r.weather.rank !== 'calm').sort((a, b) => Number(b.weather!.rank === 'danger') - Number(a.weather!.rank === 'danger'));
  const reason = ({ temperature, gusts, rain }: Weather) => {
    const deg = `${num(d.lang, temperature)}\u00A0°C`;
    return [gusts >= 17 && w.gusts(`${num(d.lang, gusts)}\u00A0${unitName('m/s', d.lang)}`), rain >= 20 && w.rain(`${num(d.lang, rain)}\u00A0${unitName('mm', d.lang)}`), (temperature <= -25 || temperature >= 36) && deg].filter(Boolean).join(', ');
  };
  const text = [
    `${day[0]!.toUpperCase()}${day.slice(1)}. ${idle ? w.leaves(clock(first.leave), first.point.name) : ask.back ? w.first(clock(first.arrive), first.point.name) : w.begins(clock(first.arrive), first.point.name)} ${home ? w.returns(clock(home.at)) : w.ends(clock(last.leave))}`,
    `${(drives ? w.driving : w.moving)(f.duration(round.drive))}${stay ? `, ${w.staying(f.duration(stay * 60 * count), each)}` : ''}. ${w.traffic}`,
    later.length > 0 && w.postpone(names(later.map((p) => p.name)), clock(span.to)),
    ...bad.slice(0, 2).map((r) => (r.weather!.rank === 'danger' ? w.danger : w.watch)(r.point.name, clock(r.arrive), reason(r.weather!))),
    out.length > 0 && w.noRoad(names(out.map((p) => p.name))),
    cut.length > 0 && w.noWay(names(cut.map((p) => p.name))),
    ...missing,
  ].filter(Boolean).join(' ');
  const rough = rows.filter((r) => r.point.rough).map((r) => r.point.name);
  const forecast = (await Promise.race([forecasts, Promise.resolve([])]).catch(() => [])).find((x) => x);
  const from = rows.some((r) => r.weather) ? forecast?.source?.attribution || forecast?.source?.name || 'ECMWF' : '';
  const note = [
    w.note(from),
    ask.stay === null && w.assumed(each),
    guessed && w.zone(`UTC${zone < 0 ? '−' : '+'}${Math.abs(zone)}`),
    ...far.filter((x) => rows.some((r) => r.point === x.p)).slice(0, 3).map((x) => w.offRoad(x.p.name, f.distance(x.m))),
    rough.length > 0 && w.rough(names(rough)),
    own && w.sent,
  ].filter(Boolean).join(' ');
  const line = (r: Row, i: number) => {
    const hours = r.arrive === r.leave ? clock(r.arrive) : `${clock(r.arrive)}–${clock(r.leave)}`;
    return { name: w.stop(i + 1, r.point.name), value: [r.leg && f.distance(r.leg.distance), hours, r.weather && `${num(d.lang, r.weather.temperature)}°`].filter(Boolean).join(' · '), place: placeOf(r.point) };
  };
  const title = days ? w.long(f.duration(whole / 1000)) : later.length ? w.some(num(d.lang, count), w.ofPlaces(all)) : w.title(w.ofPlaces(count), f.duration(whole / 1000), f.distance(round.distance));
  const answer: Answer = {
    title, text, note, own,
    rows: [
      ...rows.map(line),
      ...(home ? [{ name: first.point.name, value: [f.distance(home.leg.distance), clock(home.at)].join(' · '), place: placeOf(first.point) }] : []),
      ...later.map((p) => ({ name: p.name, value: w.later, place: placeOf(p) })),
    ],
    view: () => createElement(DayView, { round, words: w }),
    actions: [
      { label: w.pdf, icon: FileText, run: () => void import('./day-pdf').then((m) => m.dayPdf(round, { title, text, note, lang: d.lang })).catch((e: unknown) => (console.error(e), toast(w.failed, { tone: 'error' }))) },
      { label: w.csv, icon: FileDown, run: () => download(`${fileName(round, w.file)}.csv`, csvOf(round, w.sheet, clock, d.lang === 'en' ? ',' : ';'), 'text/csv;charset=utf-8') },
      ...(rows.length + (home ? 1 : 0) <= MAX_POINTS ? [{ label: w.open, icon: RouteIcon, run: () => openRoute(round) }] : []),
    ],
  };
  d.answer(answer);
  // What comes after the first place may be planned anew when one is late.
  lastRound.set({ courses: [{ start: first.point, from: first.leave, home: home && first.point, stops: rows.slice(1).map((r) => ({ point: r.point, arrive: r.arrive, leave: r.leave, load: 1, window: null })) }], until: Math.max(span.to, last.leave), stay, capacity: null, profile: ask.profile });

  // The words stand while the camera goes along the way.
  const stops = [...rows.map((r) => r.point.at), ...(home ? [first.point.at] : [])];
  nano.set({ phase: 'show', there: true });
  await new Promise(requestAnimationFrame);
  await new Promise((ok) => setTimeout(ok, 60));
  if (d.signal.aborted) return;
  const lon = d.map.camera().center[0];
  const rest = frameOf([...round.line, ...later.map((p) => p.at)]);
  if (!rest) return;
  const shot = { ...rest, center: near(rest.center!, lon) };
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const away = haversine(d.map.camera().center, rest.center!) > 1_500_000;
  const playing = d.map.play(still ? [{ ...shot, ms: 0 }] : flight(stops, { ...shot, ...(away && { ms: 3000 }) }, lon, round.distance));
  const stop = () => playing.stop();
  d.signal.addEventListener('abort', stop, { once: true });
  await playing.done;
  d.signal.removeEventListener('abort', stop);
}

export function csvOf(r: Round, head: readonly string[], clock: (at: number) => string, by: ',' | ';'): string {
  const km = (l: Leg | null) => (l ? Math.round(l.distance / 100) / 10 : null);
  const min = (l: Leg | null) => (l ? Math.ceil(l.duration / 60) : null);
  const at = (p: LngLat) => [+p[1].toFixed(6), +p[0].toFixed(6)];
  const first = r.rows[0]!.point;
  return toCsv(
    head,
    [
      ...r.rows.map((x, i) => [i + 1, x.point.name, clock(x.arrive), clock(x.leave), km(x.leg), min(x.leg), x.weather && Math.round(x.weather.temperature * 10) / 10, ...at(x.point.at)]),
      ...(r.home ? [[r.rows.length + 1, first.name, clock(r.home.at), null, km(r.home.leg), min(r.home.leg), null, ...at(first.at)]] : []),
      ...r.later.map((p) => [null, p.name, null, null, null, null, null, ...at(p.at)]),
    ],
    by,
  );
}

function openRoute(r: Round) {
  const via = [...r.rows.map((x) => x.point), ...(r.home ? [r.rows[0]!.point] : [])];
  via.forEach((p) => setLabel(p.at, p.name));
  closeNano();
  go({ panel: 'route', via: via.map((p) => p.at), profile: r.profile, alt: 0, avoid: [], vehicle: {} });
}
