import type { LngLat } from '@jafari/maps';
import { FileDown, FileText, Route as RouteIcon } from 'lucide-react';
import { createElement } from 'react';
import { t } from '../../i18n';
import { dayDict } from '../../i18n/nano-day';
import { fleetDict } from '../../i18n/nano-fleet';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { ApiError, isAbort, type Profile } from '../../lib/api';
import { datasets } from '../../lib/data';
import { go, MAX_POINTS } from '../../lib/nav';
import { download } from '../../lib/share';
import { setLabel } from '../route/store';
import { type Point, pointsOf } from './day-find';
import { type Course, lastRound } from './day-last';
import { type Fleet, planFleet } from './day-fleet';
import { clockAt, nights, USUAL, windowOf, zoneAt } from './day-plan';
import { matrixOf, MOST, wayOf } from './day-roads';
import type { DayAsk } from './day-words';
import { type Place, squareAround } from './facts';
import { makePdf } from './fleet-run';
import { colorOf, FleetView } from './FleetView';
import { type FleetRound, readWindow, type Window } from './fleet-words';
import { own } from './own-store';
import { toCsv } from './own-table';
import { look } from './road-run';
import type { RoadPin } from './RoadView';
import { closeNano } from './show';
import { nano } from './store';
import type { Answer, Doing } from './turns';

const MINUTE = 60_000;
const DAY = 86_400_000;

interface Want {
  point: Point;
  window: Window | null;
  load: number;
}
interface Row extends Want {
  arrive: number;
  begin: number;
  leave: number;
  distance: number;
  duration: number;
  was?: number;
}
interface Tour {
  start: Point;
  from: number;
  home: { point: Point; at: number; distance: number; duration: number } | null;
  rows: Row[];
  line: LngLat[];
  load: number;
  distance: number;
  end: number;
}

/** The hours and loads of places: in brackets after a name, or in a column of the table. */
export function wantsOf(points: readonly Point[], cars: FleetRound): Want[] {
  const { table } = own.get();
  const column = (words: RegExp, not?: number) => table?.columns.findIndex((c, i) => i !== not && c.role === null && words.test(c.title)) ?? -1;
  const when = column(/окн[оа]|интервал|время|уақыт|window|time|hours/iu);
  const load = column(/загрузк|вес|масс|мест|короб|объ[её]м|груз|заказ|количеств|жүк|салмақ|саны|load|weight|volume|boxes|orders|quantity/iu, when);
  return points.map((point) => {
    const row = point.row !== undefined ? table?.cells[point.row] : undefined;
    const said = cars.marks.find((m) => m.before.toLowerCase().endsWith((point.said ?? point.name).toLowerCase())) ?? null;
    const cell = row && when >= 0 ? row[when] : null;
    const n = point.row !== undefined && load >= 0 ? table?.values[point.row]?.[load] : null;
    return { point, window: said?.window ?? (typeof cell === 'string' ? readWindow(cell) : null), load: said?.load ?? n ?? 1 };
  });
}
const placeOf = (p: Point): Place => ({ name: p.name, at: p.at, class: 'place', bounds: squareAround(p.at, 1.2), land: null });

interface Job {
  start: Point;
  home: Point | null;
  wants: readonly Want[];
  vehicles: number;
  capacity: number | null;
  from: number;
  until: number;
  stay: number;
  profile: Profile;
}
/** Which vehicle goes where, with the ways themselves. */
async function solve(d: Doing, j: Job, dataset: string, zone: number): Promise<{ tours: Tour[]; left: Point[]; out: Point[] }> {
  const all = [j.start, ...j.wants.map((x) => x.point), ...(j.home && j.home !== j.start ? [j.home] : [])];
  const m = await matrixOf(all.map((p) => p.at), j.profile, d.lang, dataset, d.signal);
  const some = j.wants.map((x, i) => ({ ...x, i: i + 1 })).filter((x) => m.waypoints[x.i]);
  const out = j.wants.filter((_, i) => !m.waypoints[i + 1]).map((x) => x.point);
  if (!m.waypoints[0]) return { tours: [], left: some.map((x) => x.point), out: [j.start, ...out] };
  // The way back is to the home, which after a delay is not where one sets out from.
  const end = j.home && j.home !== j.start ? all.length - 1 : 0;
  const ids = [0, ...some.map((x) => x.i)];
  const table = (v: readonly (readonly (number | null)[])[]) => ids.map((a) => ids.map((b) => (a === b ? 0 : (v[a]![b || end] ?? null))));
  const [times, ways] = [table(m.durations), table(m.distances)];
  const midnight = Math.floor((j.from + zone * 3_600_000) / DAY) * DAY - zone * 3_600_000;
  const seconds = (minutes: number) => (midnight + minutes * MINUTE - j.from) / 1000;
  const f: Fleet = { times, stops: some.map((x) => ({ open: x.window ? Math.max(0, seconds(x.window.from)) : 0, close: x.window ? seconds(x.window.to) : Infinity, load: x.load })), vehicles: j.vehicles, capacity: j.capacity, stay: j.stay * 60, most: (j.until - j.from) / 1000, back: !!j.home };
  const plan = planFleet(f);
  const at = (s: number) => j.from + Math.round(s / 60) * MINUTE;
  const tours = await Promise.all(
    plan.tours.map(async (x): Promise<Tour> => {
      const way = [j.start, ...x.order.map((p) => some[p - 1]!.point), ...(j.home ? [j.home] : [])];
      const { line } = await wayOf(way.map((p) => p.at), j.profile, d.lang, dataset, d.signal);
      const rows = x.order.map((p, i): Row => {
        const a = i ? x.order[i - 1]! : 0;
        return { ...some[p - 1]!, arrive: at(x.arrive[i]!), begin: at(x.begin[i]!), leave: at(x.begin[i]! + f.stay), distance: ways[a]![p] ?? 0, duration: times[a]![p] ?? 0 };
      });
      const z = x.order.at(-1)!;
      const home = j.home && { point: j.home, at: at(x.end), distance: ways[z]![0] ?? 0, duration: times[z]![0] ?? 0 };
      return { start: j.start, from: j.from, home, rows, line, load: x.load, distance: rows.reduce((s, r) => s + r.distance, home?.distance ?? 0), end: at(x.end) };
    }),
  );
  return { tours, left: plan.left.map((p) => some[p - 1]!.point), out };
}

/** "Объедь двумя машинами Талгар (10–12), Каскелен и Конаев". */
export async function share(d: Doing, ask: DayAsk, cars: FleetRound) {
  const w = fleetDict[d.lang];
  const day = dayDict[d.lang];
  const isOwn = ask.from === 'table';
  const tell = (a: Pick<Answer, 'title' | 'text'>) => d.answer({ ...a, own: isOwn });
  const dataset = datasets.get().current;
  const found = await pointsOf(ask, d);
  if (d.signal.aborted) return;
  if (typeof found === 'string') return tell(found === 'need' ? w.need : day[found]);
  if (!dataset) return tell(day.noRoads);
  const start = found.start ?? found.list[0];
  const visits = found.list.filter((p) => p !== start);
  if (!start || !visits.length) return tell(w.need);
  if (visits.length + 1 > MOST) return tell(w.tooMany(num(d.lang, MOST - 1)));
  await d.tour([], null);
  nano.set({ phase: 'looking' });
  const now = Date.now();
  const { hours: zone } = zoneAt(start.at, now);
  const span = windowOf(ask, now, zone);
  const stay = ask.stay ?? USUAL.stay;
  const wants = wantsOf(visits, cars);
  const job: Job = { start, home: ask.back ? start : null, wants, vehicles: cars.vehicles, capacity: cars.capacity, from: span.from, until: span.to, stay, profile: ask.profile };
  try {
    const got = await solve(d, job, dataset.id, zone);
    if (d.signal.aborted) return;
    if (!got.tours.length) return tell({ title: day.noRoads.title, text: [got.out.length && day.noRoad(got.out.map((p) => p.name).join(', ')), got.left.length && w.leftOut(got.left.map((p) => p.name).join(', '))].filter(Boolean).join(' ') });
    await render(d, got, job, zone, {
      own: isOwn,
      said: [!found.start && w.base(start.name), cars.capacity !== null && w.hold(num(d.lang, cars.capacity)), cars.capacity !== null && wants.every((x) => x.load === 1) && w.noLoads, got.tours.length < cars.vehicles && w.spareCars(got.tours.length), found.lost.length > 0 && day.lost(found.lost.join(', '))],
      assumed: ask.stay === null,
    });
  } catch (e) {
    failed(d, e, tell);
  }
}
function failed(d: Doing, e: unknown, tell: (a: Pick<Answer, 'title' | 'text'>) => void) {
  if (d.signal.aborted || isAbort(e)) return;
  if (!(e instanceof ApiError)) throw e;
  tell(e.status >= 500 || e.status === 429 || e.code === 'offline' ? fleetDict[d.lang].busy : dayDict[d.lang].noRoads);
}

/** What is left of the day when all are so many minutes behind. */
export async function late(d: Doing, minutes: number) {
  const w = fleetDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const last = lastRound.get();
  const dataset = datasets.get().current;
  if (!dataset) return d.answer(dayDict[d.lang].noRoads);
  const now = Date.now();
  const delay = minutes * MINUTE;
  const left = last.courses.flatMap((c) => {
    // Behind by so much one is where one should have been so long ago.
    const done = c.stops.filter((s) => s.arrive + delay <= now);
    const rest = c.stops.slice(done.length);
    const at = done.at(-1);
    return rest.length ? [{ start: at?.point ?? c.start, from: at ? Math.max(now, at.leave + delay) : c.from + delay, home: c.home, rest }] : [];
  });
  if (!left.length) return d.answer(w.lateDone);
  await d.tour([], null);
  nano.set({ phase: 'looking' });
  const { hours: zone } = zoneAt(left[0]!.start.at, now);
  try {
    const all = { tours: [] as Tour[], left: [] as Point[], out: [] as Point[] };
    for (const c of left) {
      const got = await solve(d, { start: c.start, home: c.home, wants: c.rest, vehicles: 1, capacity: last.capacity, from: c.from, until: last.until, stay: last.stay, profile: last.profile }, dataset.id, zone);
      if (d.signal.aborted) return;
      for (const x of got.tours) x.rows = x.rows.map((r) => ({ ...r, was: c.rest.find((s) => s.point === r.point)?.arrive }));
      all.tours.push(...got.tours);
      all.left.push(...got.left);
      all.out.push(...got.out);
    }
    const title = w.latePlan(f.duration(minutes * 60));
    const names = (list: readonly Point[]) => list.map((p) => p.name).join(', ');
    if (!all.tours.length) return d.answer({ title, text: w.leftOut(names(all.left)), own: true });
    await render(d, all, { ...left[0]!, wants: [], vehicles: left.length, capacity: last.capacity, until: last.until, stay: last.stay, profile: last.profile }, zone, { own: true, said: [], assumed: false, title });
  } catch (e) {
    failed(d, e, (a) => d.answer(a));
  }
}

async function render(d: Doing, { tours, left, out }: { tours: Tour[]; left: Point[]; out: Point[] }, job: Job, zone: number, o: { own: boolean; said: (string | false)[]; assumed: boolean; title?: string }) {
  const w = fleetDict[d.lang];
  const day = dayDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const from = Math.min(...tours.map((x) => x.from));
  const clock = (at: number) => {
    const n = nights(from, at, zone);
    return n ? day.nextDay(clockAt(at, zone), n) : clockAt(at, zone);
  };
  const count = tours.reduce((s, x) => s + x.rows.length, 0);
  const end = clock(Math.max(...tours.map((x) => x.end)));
  const names = (list: readonly Point[]) => list.map((p) => p.name).join(', ');
  const title = o.title ?? w.round(tours.length, day.places(count), f.distance(tours.reduce((s, x) => s + x.distance, 0)));
  const text = [
    o.title ? w.lateText(count, end) : w.roundText(job.start.name, clock(from), end),
    left.length > 0 && w.leftOut(names(left)),
    out.length > 0 && day.noRoad(names(out)),
    ...o.said,
    day.traffic,
  ].filter(Boolean).join(' ');
  const note = [w.roundNote, day.note(' ').split('.')[0] + '.', o.assumed && day.assumed(f.duration(job.stay * 60)), o.own && day.sent].filter(Boolean).join(' ');
  const hour = (x: Window) => (x.from === 0 ? w.until(clockAt(x.to * MINUTE, 0)) : x.to === 1440 ? w.since(clockAt(x.from * MINUTE, 0)) : `${clockAt(x.from * MINUTE, 0)}–${clockAt(x.to * MINUTE, 0)}`);
  const line = (r: Row, i: number) => ({
    name: day.stop(i + 1, r.point.name),
    value: [
      f.distance(r.distance),
      r.leave === r.arrive ? clock(r.arrive) : `${clock(r.arrive)}–${clock(r.leave)}`,
      r.begin - r.arrive >= MINUTE && w.waits(f.duration((r.begin - r.arrive) / 1000)),
      r.window && w.window(hour(r.window)),
      job.capacity !== null && w.cargo(num(d.lang, r.load, 1)),
      r.was !== undefined && r.was !== r.arrive && w.was(clock(r.was)),
    ].filter(Boolean).join(' · '),
    place: placeOf(r.point),
  });
  const open = (x: Tour) => {
    const via = [x.start, ...x.rows.map((r) => r.point), ...(x.home ? [x.home.point] : [])];
    via.forEach((p) => setLabel(p.at, p.name));
    closeNano();
    go({ panel: 'route', via: via.map((p) => p.at), profile: job.profile, alt: 0, avoid: [], vehicle: {} });
  };
  const many = tours.length > 1;
  const body = tours.flatMap((x, v) => [
    ...x.rows.map((r, i) => [v + 1, i + 1, r.point.name, clock(r.arrive), clock(r.leave), Math.round(r.distance / 100) / 10, Math.ceil(r.duration / 60), r.load, +r.point.at[1].toFixed(6), +r.point.at[0].toFixed(6)]),
    ...(x.home ? [[v + 1, x.rows.length + 1, `${x.home.point.name} (${w.returns})`, clock(x.home.at), null, Math.round(x.home.distance / 100) / 10, Math.ceil(x.home.duration / 60), null, +x.home.point.at[1].toFixed(6), +x.home.point.at[0].toFixed(6)]] : []),
  ]);
  const file = `${w.roundFile} ${new Date(from + zone * 3_600_000).toISOString().slice(0, 10)}`;
  const pins: RoadPin[] = [
    { at: job.start.at, text: '', label: job.start.name, main: true },
    ...tours.flatMap((x, v) => x.rows.map((r, i) => ({ at: r.point.at, text: String(i + 1), label: `${many ? `${w.car(v + 1)}, ` : ''}${day.stop(i + 1, r.point.name)}`, color: colorOf(v) }))),
    ...left.map((p) => ({ at: p.at, text: '', label: `${p.name}, ${day.later}`, color: '#7a8699' })),
  ];
  const lines = tours.map((x) => [x.line]);
  d.answer({
    title, text, note, own: o.own,
    rows: [
      ...tours.flatMap((x, v) => [
        ...(many ? [{ name: w.tour(v + 1, day.places(x.rows.length), f.distance(x.distance)), value: [`${clock(x.from)}–${clock(x.end)}`, job.capacity !== null && w.tourLoad(num(d.lang, x.load, 1), num(d.lang, job.capacity))].filter(Boolean).join(' · '), ...(x.rows.length + 2 <= MAX_POINTS && { run: () => open(x) }) }] : []),
        ...x.rows.map(line),
        ...(x.home ? [{ name: x.home.point.name, value: [f.distance(x.home.distance), clock(x.home.at)].join(' · '), place: placeOf(x.home.point) }] : []),
      ]),
      ...left.map((p) => ({ name: p.name, value: day.later, place: placeOf(p) })),
    ],
    actions: [
      { label: w.pdf, icon: FileText, run: () => makePdf(w, () => ({ title, text, note, lang: d.lang, head: w.roundSheet.slice(0, 8), body: body.map((r) => r.slice(0, 8)), wide: [0.8, 0.4, 3, 1, 1, 1.1, 0.9, 0.9], file })) },
      { label: w.csv, icon: FileDown, run: () => download(`${file}.csv`, toCsv(w.roundSheet, body, d.lang === 'en' ? ',' : ';'), 'text/csv;charset=utf-8') },
      ...(!many && tours[0]!.rows.length + 2 <= MAX_POINTS ? [{ label: w.route, icon: RouteIcon, run: () => open(tours[0]!) }] : []),
    ],
    view: () => createElement(FleetView, { pins, lines }),
  });
  lastRound.set({
    courses: tours.map((x): Course => ({ start: x.start, from: x.from, home: x.home?.point ?? null, stops: x.rows })),
    until: job.until, stay: job.stay, capacity: job.capacity, profile: job.profile,
  });
  await look(d, [...lines.flat(2), ...left.map((p) => p.at)]);
}
