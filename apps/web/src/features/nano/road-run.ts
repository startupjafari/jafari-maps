import type { LngLat } from '@jafari/maps';
import { Coffee, Navigation, Route as RouteIcon } from 'lucide-react';
import { createElement } from 'react';
import { t } from '../../i18n';
import { roadDict } from '../../i18n/nano-road';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { unitName } from '../../i18n/units';
import { api, ApiError, type Avoid, getRoute, isAbort, nearestSettlement, type Profile, type Route } from '../../lib/api';
import { datasets } from '../../lib/data';
import { haversine } from '../../lib/geo';
import { go, MAX_POINTS } from '../../lib/nav';
import { whereMe } from '../../map/me';
import { start as follow } from '../route/follow';
import { guided, setGuided } from '../route/spoken';
import { avoidable, letter, setLabel } from '../route/store';
import { eachOf, type Point } from './day-find';
import { clockAt, nights, zoneAt } from './day-plan';
import { matrixOf } from './day-roads';
import { frameOf, weatherIn } from './day-run';
import { forecastAt, type Place, squareAround } from './facts';
import { askPlace, myPlace, nearer, placesOf, type Said, startOf, whyNot } from './road-ends';
import { burnt, fuel, road, setFuel } from './road-store';
import type { RoadAsk, RouteAsk, When } from './road-words';
import RoadView from './RoadView';
import { closeNano, near, show } from './show';
import { nano } from './store';
import type { Answer, Doing } from './turns';
import { canSpeak, wake } from './voice-speak';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const placeOf = (p: Point): Place => ({ name: p.name, at: p.at, class: 'place', bounds: squareAround(p.at, 1.2), land: null });

export function carry(d: Doing, ask: RoadAsk): Promise<void> {
  if (ask.kind === 'zone') return zone(d, ask);
  if (ask.kind === 'meet') return meet(d, ask);
  if (ask.kind === 'fuel') return remember(d, ask);
  return way(d, ask);
}

/** The camera goes to the whole of it while the words stand. */
export async function look(d: Doing, points: readonly LngLat[]) {
  nano.set({ phase: 'show', there: true });
  await new Promise(requestAnimationFrame);
  await new Promise((ok) => setTimeout(ok, 60));
  const rest = d.signal.aborted ? null : frameOf(points);
  if (!rest) return;
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const playing = d.map.play([{ ...rest, center: near(rest.center!, d.map.camera().center[0]), ms: still ? 0 : 2400 }]);
  const stop = () => playing.stop();
  d.signal.addEventListener('abort', stop, { once: true });
  await playing.done;
  d.signal.removeEventListener('abort', stop);
}

/** The moment itself. An hour that is over today is that of tomorrow, unless today was asked for. */
export function momentOf(w: When, now: number, zone: number): number {
  const midnight = Math.floor((now + zone * HOUR) / DAY) * DAY - zone * HOUR;
  const at = midnight + (w.ahead ?? 0) * DAY + w.at * MINUTE;
  return w.ahead === null && at < now ? at + DAY : at;
}

/** Where on the way one is after so many seconds. */
export function alongAt(r: Pick<Route, 'geometry' | 'legs'>, seconds: number): LngLat {
  const steps = r.legs.flatMap((l) => l.steps);
  let left = seconds;
  for (const [i, s] of steps.entries()) {
    if (left > s.duration && i < steps.length - 1) {
      left -= s.duration;
      continue;
    }
    const line = r.geometry.slice(s.geometry_index, (steps[i + 1]?.geometry_index ?? r.geometry.length - 1) + 1);
    if (line.length < 2) return line[0] ?? r.geometry.at(-1)!;
    const parts = line.slice(1).map((p, k) => haversine(line[k]!, p));
    let far = parts.reduce((a, b) => a + b, 0) * Math.min(1, s.duration ? left / s.duration : 0);
    for (const [k, m] of parts.entries()) {
      if (far > m && k < parts.length - 1) {
        far -= m;
        continue;
      }
      const [a, b] = [line[k]!, line[k + 1]!];
      const part = m ? Math.min(1, far / m) : 0;
      return [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
    }
  }
  return r.geometry.at(-1)!;
}

/** Of the same terms as before, when the words are about the way that is on the map. */
function before(d: Doing): { points: readonly Point[]; profile: Profile; avoid: readonly Avoid[] } | null {
  const old = road.get();
  if (old.points.length > 1 && d.last?.answer && d.last.answer === old.answer) return old;
  if (d.last?.plan.do === 'route' && d.last.places.length > 1) return { points: d.last.places.map((p) => ({ name: p.name, at: p.at })), profile: 'car', avoid: [] };
  return null;
}

async function way(d: Doing, ask: RouteAsk) {
  const w = roadDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const dataset = datasets.get().current;
  if (!dataset) return d.answer(w.noRoads);
  await d.tour([], null);
  nano.set({ phase: 'looking' });
  const tell = (a: Said) => d.answer(a);

  const old = !ask.from && !ask.to ? before(d) : null;
  const names = [...(ask.from ? [ask.from] : []), ...ask.via, ...(ask.to ? [ask.to] : [])];
  const got = await placesOf(names, d);
  if (d.signal.aborted) return;
  if ('lost' in got) return tell(w.lost(got.lost.join(', ')));
  const list = [...got.found];
  let from = ask.from ? list.shift()! : null;
  let to = ask.to ? list.pop()! : (old?.points.at(-1) ?? null);
  let via = [...(old?.points.slice(1, -1) ?? []), ...list];
  let assumed: string | null = null;
  // To be led from somewhere else than where one stands makes no sense: only then the browser is asked for the place.
  const me = ask.lead && !from ? ((whereMe() && myPlace(d)) ?? (await askPlace(d))) : null;
  if (!from) {
    const first = old?.points[0];
    from = me ?? first ?? null;
    if (!from) {
      const s = await startOf(null, d);
      if (!s || 'lost' in s) return tell(w.noStart);
      from = s.at;
      if (!s.told) assumed = s.at.name;
    }
  }
  const start = from.at;
  if (to && ask.to) to = await nearer(to, ask.to, start, d);
  if (ask.via.length) via = [...via.slice(0, via.length - list.length), ...(await Promise.all(list.map((p, i) => nearer(p, ask.via[i]!, start, d))))];
  if (!to || (to.at[0] === from.at[0] && to.at[1] === from.at[1])) return tell(to ? w.noStart : w.noEnd);
  const points = [from, ...via, to];
  if (points.length > MAX_POINTS) return tell(w.many);
  const profile = ask.profile ?? old?.profile ?? 'car';
  const avoid = avoidable(profile, [...new Set([...(old?.avoid ?? []), ...ask.avoid])]);
  const at = points.map((p) => p.at);
  const get = (no: Avoid[]) => getRoute({ profile, points: at, alternatives: 0, lang: d.lang, avoid: no }, dataset.id, d.signal);
  let route: Route;
  let free: Route | null = null;
  try {
    const [mine, other] = await Promise.all([get(avoid), avoid.length ? get([]).catch(() => null) : null]);
    route = mine.routes[0]!;
    free = other?.routes[0] ?? null;
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    return tell(whyNot(e, d));
  }
  if (!route) return tell(w.none);

  /* The hours. */
  const now = Date.now();
  const zone = zoneAt(from.at, now).hours;
  const ms = Math.ceil(route.duration / 60) * MINUTE;
  const clock = (x: number) => clockAt(x, zone);
  const day = (x: number) => w.day[nights(now, x, zone)] ?? f.date(x);
  const time = f.duration(route.duration);
  let leave = ask.leave ? momentOf(ask.leave, now, zone) : now;
  const hours: string[] = [];
  if (ask.by) {
    let arrive = momentOf(ask.by, now, zone);
    if (arrive - ms < now) {
      if (ask.by.ahead !== null) hours.push(w.late(clock(arrive), time));
      arrive += DAY;
    }
    leave = arrive - ms;
    hours.push(`${(profile === 'foot' ? w.goAt : w.leaveAt)(clock(leave), day(leave))}, ${w.toBe(to.name, clock(arrive))}`, w.spare(time, clock(leave - 15 * MINUTE)));
  } else hours.push(ask.leave ? w.arriveIf(clock(leave), clock(leave + ms)) : w.arrive(clock(now + ms)));

  /* The weather when one passes. */
  const rows: NonNullable<Answer['rows']>[number][] = [];
  const skies: string[] = [];
  let forecast = '';
  if (ask.weather) {
    const n = Math.max(2, Math.min(6, Math.ceil(route.duration / 1800) + 1));
    const spots = Array.from({ length: n }, (_, i) => {
      const s = (route.duration * i) / (n - 1);
      return { at: i ? (i === n - 1 ? to.at : alongAt(route, s)) : from.at, when: leave + s * 1000 };
    });
    const [towns, all] = await Promise.all([
      eachOf(spots, (s) => nearestSettlement(s.at, d.lang, dataset.id, d.signal).catch(() => null)),
      eachOf(spots, (s) => forecastAt(s.at, d.signal).catch(() => null)),
    ]);
    if (d.signal.aborted) return;
    const source = all.find((x) => x)?.source;
    for (const [i, s] of spots.entries()) {
      const name = i === 0 ? from.name : i === n - 1 ? to.name : (towns[i]?.name ?? `${s.at[1].toFixed(2)}, ${s.at[0].toFixed(2)}`);
      const x = weatherIn(all[i] ?? null, s.when);
      if (!x) continue;
      forecast ||= source?.attribution || source?.name || 'ECMWF';
      const deg = `${num(d.lang, x.temperature)}\u00A0°C`;
      const gusts = w.gusts(`${num(d.lang, x.gusts)}\u00A0${unitName('m/s', d.lang)}`);
      const rain = w.rain(`${num(d.lang, x.rain, x.rain < 10 ? 1 : 0)}\u00A0${unitName('mm', d.lang)}`);
      rows.push({ name: `${clock(s.when)} · ${name}`, value: [deg, x.rain >= 0.1 && rain, x.gusts >= 10 && gusts].filter(Boolean).join(' · '), place: placeOf({ name, at: s.at }) });
      if (x.rank !== 'calm') skies.push(w.danger(name, clock(s.when), [x.gusts >= 14 && gusts, x.rain >= 5 && rain, deg].filter(Boolean).join(', ')));
    }
    if (!rows.length) skies.push(w.noWeather);
    else if (!skies.length) skies.push(w.calm);
  } else if (via.length) route.legs.forEach((l, i) => rows.push({ name: w.leg(i + 1, points[i + 1]!.name), value: `${f.distance(l.distance)} · ${f.duration(l.duration)}`, place: placeOf(points[i + 1]!) }));

  /* What it costs. */
  const engine = profile === 'car' || profile === 'truck';
  const money: string[] = [];
  const own = fuel.get();
  const cost = burnt(route.distance, own);
  if (ask.cost && !engine) money.push(w.noEngine);
  else if (ask.cost && (!cost || cost.money === null)) money.push(cost ? w.fuel(w.litres(num(d.lang, cost.litres, 1)), '') : w.needNorm);
  else if (ask.cost && cost) money.push(w.fuel(w.litres(num(d.lang, cost.litres, 1)), `${num(d.lang, cost.money!)}\u00A0${own.money}`));

  const longer = free ? route.duration - free.duration : 0;
  const tolls = route.tolls?.length ?? 0;
  const leads = ask.lead && me !== null;
  const text = [
    ...hours,
    avoid.length > 0 && `${w.kept(avoid.map((a) => w.avoided[a]).join(', '))}${free ? (longer > 45 ? w.longer(f.duration(longer)) : w.same) : '.'}`,
    tolls > 0 && w.tolls(tolls),
    via.length > 0 && !rows.length && w.stops(via.map((p) => p.name).join(', ')),
    ...skies.slice(0, 2),
    ...money,
    engine && w.noTraffic,
    ask.lead && !me && w.noGps,
    ask.lead && !canSpeak(d.lang) && w.noVoice,
    assumed && w.fromLast(assumed),
  ].filter(Boolean).join(' ');
  const note = [
    engine ? w.source : w.footSource,
    avoid.includes('toll') && w.tollNote,
    avoid.includes('unpaved') && w.unpavedNote,
    profile === 'truck' && w.truckNote,
    forecast && w.weather(forecast),
    ask.cost && cost && w.fuelNote(w.litres(num(d.lang, own.litres!, 1)), own.price === null ? '' : `${num(d.lang, own.price, 2)}\u00A0${own.money}`),
  ].filter(Boolean).join(' ');
  const opens = () => {
    points.forEach((p) => setLabel(p.at, p.name));
    closeNano();
    go({ panel: 'route', via: at, profile, alt: 0, avoid, vehicle: {} });
  };
  const lead = () => {
    wake();
    setGuided(true);
    opens();
    follow({ dataset: dataset.id, profile, avoid }, route, points.map((p, i) => ({ position: p.at, letter: letter(i), name: p.name })));
  };
  const mine = whereMe();
  const canLead = mine !== null && haversine(mine, from.at) < 300;
  const answer: Answer = {
    title: w.title(points.length > 4 ? `${from.name} → … → ${to.name}` : points.map((p) => p.name).join(' → '), time, f.distance(route.distance), w.mode[profile]),
    text, note, rows,
    view: () => createElement(RoadView, { line: route.geometry, pins: points.map((p, i) => ({ at: p.at, text: letter(i), label: p.name })), dots: route.tolls, fuel: ask.cost && engine ? { metres: route.distance, lang: d.lang } : undefined }),
    actions: [
      ...(canLead ? [{ label: profile === 'foot' ? w.walk : w.go, icon: Navigation, run: lead }] : []),
      { label: w.open, icon: RouteIcon, run: opens },
    ],
  };
  road.set({ answer, points, profile, avoid, route });
  if (leads) return lead();
  if (ask.lead && !guided()) setGuided(true);
  d.answer(answer);
  await look(d, route.geometry);
}

// ------------------------------------------------------ what can be reached --

interface Zones {
  zones: { minutes: number; area: number; geometry: { type: 'MultiPolygon'; coordinates: LngLat[][][] } }[];
  resolution: number;
}
async function zone(d: Doing, ask: Extract<RoadAsk, { kind: 'zone' }>) {
  const w = roadDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const dataset = datasets.get().current;
  if (!dataset) return d.answer(w.noRoads);
  if (ask.minutes.some((m) => m > 120)) return d.answer(w.tooLong);
  await d.tour([], null);
  nano.set({ phase: 'looking' });
  const s = await startOf(ask.from, d);
  if (d.signal.aborted) return;
  if (!s) return d.answer(w.noStart);
  if ('lost' in s) return d.answer(w.lost(s.lost.join(', ')));
  const profile = ask.profile ?? 'car';
  let r: Zones;
  try {
    r = await api<Zones>(`/reach?dataset=${encodeURIComponent(dataset.id)}`, { method: 'POST', body: { profile, point: s.at.at, minutes: ask.minutes, lang: d.lang }, signal: d.signal });
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    return d.answer(whyNot(e, d));
  }
  const last = r.zones.at(-1);
  const edge = last?.geometry.coordinates.flatMap((p) => p[0] ?? []) ?? [];
  if (!last || !edge.length) return d.answer(w.zoneNone);
  const far = edge.reduce((m, p) => Math.max(m, haversine(s.at.at, p)), 0);
  const drives = profile === 'car' || profile === 'truck';
  const time = f.duration(last.minutes * 60);
  d.answer({
    title: w.zoneTitle(s.at.name, time, w.mode[profile]),
    text: [w.zoneText(time, f.area(last.area), f.distance(far)), drives && w.noTraffic, !s.told && w.fromLast(s.at.name)].filter(Boolean).join(' '),
    rows: r.zones.length > 1 ? r.zones.map((z) => ({ name: f.duration(z.minutes * 60), value: f.area(z.area) })) : undefined,
    note: `${drives ? w.source : w.footSource} ${w.zoneNote(f.distance(r.resolution))}`,
    view: () => createElement(RoadView, { zones: r.zones.map((z) => z.geometry.coordinates).reverse(), pins: [{ at: s.at.at, text: '', label: s.at.name }] }),
  });
  await look(d, edge);
}

// ------------------------------------------------------------- where to meet --

const PEOPLE = 8;
/** The longest way counts; of two alike the one where all together go less. */
const worth = (times: readonly (number | null)[]) => (times.some((x) => x === null) ? Infinity : Math.max(...(times as number[])) + times.reduce<number>((a, b) => a + b!, 0) / times.length / 10);

const TOO_FAR = 3_000_000;
/** The large city from which the farthest of them is as near as can be, in a straight line. */
async function halfway(d: Doing, who: readonly Point[]) {
  const w = roadDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const { CITIES } = await import('./cities');
  const far = (at: LngLat) => Math.max(...who.map((p) => haversine(p.at, at)));
  const city = CITIES.reduce((a, b) => (far(b.at) < far(a.at) ? b : a));
  const name = city.names[d.lang];
  d.answer({
    title: w.meetFar(name),
    text: w.meetFarText(f.distance(far(city.at))),
    rows: who.map((p) => ({ name: p.name, value: f.distance(haversine(p.at, city.at)), place: placeOf(p) })),
    note: w.meetFarNote,
    view: () => createElement(RoadView, { pins: [{ at: city.at, text: '★', label: name, main: true }, ...who.map((p, i) => ({ at: p.at, text: letter(i), label: p.name }))] }),
  });
  await look(d, [...who.map((p) => p.at), city.at]);
}

async function meet(d: Doing, ask: Extract<RoadAsk, { kind: 'meet' }>) {
  const w = roadDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const dataset = datasets.get().current;
  if (!dataset) return d.answer(w.noRoads);
  let who: Point[];
  if (ask.names.length > 1) {
    if (ask.names.length > PEOPLE) return d.answer(w.meetMany);
    await d.tour([], null);
    nano.set({ phase: 'looking' });
    const got = await placesOf(ask.names, d);
    if (d.signal.aborted) return;
    if ('lost' in got) return d.answer(w.lost(got.lost.join(', ')));
    who = got.found;
  } else {
    who = (d.last?.places ?? []).slice(0, PEOPLE).map((p) => ({ name: p.name, at: p.at }));
    if (who.length < 2) return d.answer(w.meetNeed);
    await d.tour([], null);
    nano.set({ phase: 'looking' });
  }
  const profile = ask.profile ?? 'car';
  const homes = who.map((p) => p.at);
  // Of ways across the world there is nothing to count: nobody drives them to meet.
  if (homes.some((a) => homes.some((b) => haversine(a, b) > TOO_FAR))) return halfway(d, who);
  const [xs, ys] = [homes.map((p) => p[0]), homes.map((p) => p[1])];
  let box = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)] as [number, number, number, number];
  // Two houses on one street are a line, and the best place may be beside it.
  const pad = Math.max(0.004, (box[2] - box[0]) * 0.1, (box[3] - box[1]) * 0.1);
  box = [box[0] - pad, box[1] - pad, box[2] + pad, box[3] + pad];
  const room = 30 - who.length;
  const cols = 5;
  const lines = Math.floor(room / cols);
  let best: { at: LngLat; road: string | null; times: number[]; ways: number[]; cost: number } | null = null;
  try {
    for (let pass = 0; pass < 3; pass++) {
      const [w0, s0, e0, n0] = box;
      const [dx, dy] = [(e0 - w0) / cols, (n0 - s0) / lines];
      const spots = Array.from({ length: cols * lines }, (_, i): LngLat => [w0 + dx * ((i % cols) + 0.5), s0 + dy * (Math.floor(i / cols) + 0.5)]);
      const m = await matrixOf([...homes, ...spots], profile, d.lang, dataset.id, d.signal, who.length);
      for (const i of spots.keys()) {
        const on = m.waypoints[who.length + i];
        const times = homes.map((_, p) => m.durations[p]![who.length + i]!);
        if (!on || on.distance > 2000 || times.some((x) => x == null)) continue;
        const cost = worth(times);
        if (!best || cost < best.cost) best = { at: on.position, road: on.name, times, ways: homes.map((_, p) => m.distances[p]![who.length + i] ?? 0), cost };
      }
      if (!best) return d.answer(w.none);
      box = [best.at[0] - dx * 0.9, best.at[1] - dy * 0.9, best.at[0] + dx * 0.9, best.at[1] + dy * 0.9];
    }
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    if (!(e instanceof ApiError)) throw e;
    return d.answer(whyNot(e, d));
  }
  const town = await nearestSettlement(best!.at, d.lang, dataset.id, d.signal).catch(() => null);
  if (d.signal.aborted) return;
  const { at, road: street, times, ways } = best!;
  const name = [town?.name, street].filter(Boolean).join(', ') || w.meetNear(who[0]!.name);
  d.answer({
    title: w.meet(name),
    text: [w.meetText(f.duration(Math.max(...times)), f.duration(Math.max(...times) - Math.min(...times))), w.meetNote, (profile === 'car' || profile === 'truck') && w.noTraffic].filter(Boolean).join(' '),
    rows: who.map((p, i) => ({ name: p.name, value: `${f.duration(times[i]!)} · ${f.distance(ways[i]!)}`, place: placeOf(p) })),
    note: profile === 'foot' || profile === 'bicycle' ? w.footSource : w.source,
    view: () => createElement(RoadView, { pins: [{ at, text: '★', label: name, main: true }, ...who.map((p, i) => ({ at: p.at, text: letter(i), label: p.name }))] }),
    actions: town?.name ? [{ label: w.cafesLabel, icon: Coffee, run: () => void show(w.cafes(town.name)) }] : undefined,
  });
  await look(d, [...homes, at]);
}

function remember(d: Doing, ask: Extract<RoadAsk, { kind: 'fuel' }>): Promise<void> {
  const w = roadDict[d.lang];
  const signs: readonly [RegExp, string][] = [[/^руб|₽|^р$|rub/i, '₽'], [/тен|тең|тг|kzt|₸/i, '₸'], [/дол|dol|\$|usd/i, '$'], [/евр|eur|€/i, '€'], [/^сом/i, 'сом'], [/^сум/i, 'сум']];
  const money = ask.money && (signs.find(([r]) => r.test(ask.money!))?.[1] ?? ask.money);
  setFuel({ ...(ask.litres !== null && { litres: ask.litres }), ...(ask.price !== null && { price: ask.price }), ...(money && { money }) });
  // The way that is on the map is counted anew at once.
  if (before(d)) return way(d, { kind: 'route', from: null, to: null, via: [], profile: null, avoid: [], by: null, leave: null, weather: false, cost: true, lead: false });
  const f = fuel.get();
  d.answer({ title: w.saved.title, text: w.saved.text(ask.litres === null ? '' : w.litres(num(d.lang, ask.litres, 1)), ask.price === null ? '' : `${num(d.lang, ask.price, 2)}\u00A0${f.money}`) });
  return Promise.resolve();
}
