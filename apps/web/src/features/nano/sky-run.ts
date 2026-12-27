import type { Language, LngLat, Overlay } from '@jafari/maps';
import { Download, Sunset } from 'lucide-react';
import { createElement } from 'react';
import { t } from '../../i18n';
import { skyDict } from '../../i18n/nano-sky';
import { passesDict, TOWARDS } from '../../i18n/passes';
import { dayTime, num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { unitName } from '../../i18n/units';
import { getRoute, isAbort } from '../../lib/api';
import { getMarks, getThing, type PointForecast } from '../../lib/catalog';
import { haversine } from '../../lib/geo';
import { isPhone } from '../../lib/media';
import { getPasses, height as heightAt, side, sorted, told } from '../../lib/passes';
import { catalogStore } from '../layers/store';
import { answersDict } from '../../i18n/nano-answers';
import { Missing, placeOr } from './answers';
import { citiesOf } from './cities';
import { frameOf } from './day-run';
import Drawn from './Drawn';
import { dataset, ofTable, saved } from './mine-objects';
import { calmly, each } from './mine-events';
import { weatherOf } from './mine-weather';
import { FALLS, hoursOf, outlook, strength } from './judge';
import { forecastAt, type Place, squareAround } from './facts';
import { saveCsv } from './own-save';
import { near } from './show';
import * as J from './sky-judge';
import type { SkyAsk } from './sky-read';
import type { Topic } from './plan';
import type { Answer, Doing, How } from './turns';

const DAY = 24 * J.HOUR;
const NB = '\u00A0';
export const words = (lang: Language) => {
  const f = makeFormat(lang, t().units);
  const minus = (s: string) => s.replace('-', '−');
  return {
    n: (v: number, digits = 0) => minus(num(lang, v, digits)),
    of: (v: number, unit: string, digits = 0) => minus(`${num(lang, v, digits)}${NB}${unitName(unit, lang)}`),
    deg: (v: number) => minus(`${num(lang, Math.round(v) || 0)}${NB}°C`),
    far: (metres: number) => f.distance(metres),
    clock: (at: number) => new Intl.DateTimeFormat('ru', { hour: '2-digit', minute: '2-digit' }).format(at),
    date: (at: number) => new Intl.DateTimeFormat(lang === 'kk' ? 'ru' : lang, { weekday: lang === 'kk' ? undefined : 'short', day: 'numeric', month: lang === 'kk' ? '2-digit' : 'short' }).format(at),
  };
};
/** There are no such data on this server. */
export class NoData extends Error {}

/** Clears the map of what was shown before and holds the whole of the answer in the picture. */
export async function frame(d: Doing, points: readonly LngLat[], most = 13) {
  const whole = frameOf(points);
  if (!whole || d.signal.aborted) return;
  const lon = d.map.camera().center[0];
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  // On a phone a tall card leaves a strip, and its upper edge is under the names of the sources.
  const zoom = Math.min(whole.zoom! - (isPhone() ? 0.6 : 0), most);
  const playing = d.map.play([{ ...whole, zoom, center: near(whole.center!, lon), ms: still ? 0 : 1800 }]);
  const stop = () => playing.stop();
  d.signal.addEventListener('abort', stop, { once: true });
  await playing.done;
  d.signal.removeEventListener('abort', stop);
}
/** One place with a weather of its own: of a country its first city. */
export async function spotOf(name: string | null, d: Doing): Promise<Place | null> {
  const p = await placeOr(name, d);
  const city = p.land && citiesOf(p.land.code)[0];
  if (city) return { name: city.names[d.lang], at: city.at, class: 'city', bounds: null, land: null };
  return p.wide || p.land ? null : p;
}
export function skyHours(f: PointForecast): J.Sky[] {
  return hoursOf(f).map((h, i) => ({ ...h, dew: f.times[i]!.values['dew-point']?.value ?? null, lies: f.times[i]!.values.snow?.value ?? null }));
}
async function hoursAt(p: Place, d: Doing) {
  const f = await forecastAt(p.at, d.signal);
  if (!f?.times.length) throw new NoData();
  return { hours: skyHours(f), source: { name: 'ECMWF', ...(f.issued && { at: f.issued }) }, made: f.issued ? dayTime(d.lang, f.issued) : '' };
}

export interface Told {
  answer: Answer;
  places?: Place[];
  topic?: Topic | null;
  /** Instead of a flight to the places. */
  see?: { points: readonly LngLat[]; most?: number };
}

async function until(_: Extract<SkyAsk, { is: 'until' }>, d: Doing, p: Place): Promise<Told> {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const { hours, source, made } = await hoursAt(p, d);
  const u = J.until(hours, Date.now());
  if (!u) throw new NoData();
  const day = (at: number) => dayTime(d.lang, at);
  const span = (s: J.Span) => w.between(day(s.from), day(s.to));
  const s = w.until;
  const [title, text] =
    u.is === 'dry' ? [s.dry(p.name), s.dryText(day(u.to))]
    : u.is === 'later' ? [s.later(p.name), s.laterText(span(u.begins), u.ends ? s.stops(span(u.ends)) : s.goesOn)]
    : u.is === 'ends' ? [s.ends(p.name, span(u.ends)), u.dry > u.ends.to ? s.endsText(day(u.dry)) : '']
    : [s.goes(p.name), s.goesText(day(u.to))];
  const i = hours.findIndex((h) => h.at > Date.now());
  return {
    answer: {
      title, text: [text, w.step].filter(Boolean).join(' '),
      rows: hours.slice(i, i + 8).map((h, k) => ({ name: w.from(day(hours[i + k - 1]!.at), f.clock(h.at)), value: (h.rain ?? 0) >= FALLS ? `${(h.temperature ?? 9) <= 1 ? w.all.snow : w.all.rain} ${f.of(h.rain!, 'mm', 1)}` : answersDict[d.lang].weather.none })),
      note: `${w.forecast(made)}. ${w.clock}`,
      how: { sources: [source], method: s.how, limits: w.step },
    },
    places: [p], topic: 'rain',
  };
}

async function best(q: Extract<SkyAsk, { is: 'best' }>, d: Doing, p: Place): Promise<Told> {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const { hours, source, made } = await hoursAt(p, d);
  const list = J.days(hours, p.at[0], Date.now(), q.for);
  const [first] = list;
  if (!first) throw new NoData();
  const line = (x: J.DayOf) => `${f.deg(x.min)}…${f.deg(x.max)}, ${w.all.gusts} ${f.of(x.gusts, 'm/s')}${x.rain >= FALLS ? `, ${f.of(x.rain, 'mm', 1)}` : ''} · ${x.bad.map((b) => w.best.bad[b]).join(', ') || w.best.fine}`;
  return {
    answer: {
      title: (first.bad.length ? w.best.none : w.best[q.for])(f.date(first.at), p.name),
      text: [w.best.text(f.n(list.length)), q.for === 'work' && w.best.limits].filter(Boolean).join(' '),
      rows: list.map((x) => ({ name: f.date(x.at), value: line(x) })),
      note: w.forecast(made),
      how: { sources: [source], method: w.best.how[q.for], steps: list.map((x) => ({ name: f.date(x.at), value: line(x) })), limits: `${w.step} ${w.best.limits}` },
    },
    places: [p], topic: 'temperature',
  };
}

async function calm(q: Extract<SkyAsk, { is: 'calm' }>, d: Doing, p: Place): Promise<Told> {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const { hours, source, made } = await hoursAt(p, d);
  const tool = q.tool ?? 'none';
  const limit = q.limit ?? J.LIMITS[tool];
  const now = Date.now();
  const start = q.day ? (Math.floor(J.solar(now, p.at[0]) / 24) + q.day) * DAY - (p.at[0] / 15) * J.HOUR : now - 3 * J.HOUR;
  const end = q.day === null ? Infinity : q.day ? start + DAY : now + DAY;
  const list = J.calms(hours, limit, start, end);
  const day = (at: number) => dayTime(d.lang, at);
  // Dry ones first, then the longest: a long wet one is of no use to a drone.
  const [first] = [...list].sort((a, b) => Number(a.rain >= 1) - Number(b.rain >= 1) || b.to - b.from - (a.to - a.from) || a.from - b.from);
  const last = Math.min(end, hours.at(-1)!.at);
  const said = f.of(limit, 'm/s', 1);
  const others = [limit - 2, limit + 2].filter((v) => v >= 2);
  return {
    answer: {
      title: first ? w.calm.title(p.name, said, day(Math.max(first.from, now)), day(first.to)) : w.calm.none(p.name, said),
      text: [!first && w.calm.noneText(day(last)), w.calm.text[q.limit ? 'own' : tool], w.calm.limits].filter(Boolean).join(' '),
      rows: [
        ...list.slice(0, 6).map((c) => ({ name: w.from(day(Math.max(c.from, now)), day(c.to)), value: [w.calm.upto(f.of(c.gusts, 'm/s')), c.rain >= FALLS && w.calm.wet(f.of(c.rain, 'mm', 1))].filter(Boolean).join(', ') })),
        ...others.map((v) => ({ name: w.calm.other(f.of(v, 'm/s', 1)), value: '', ask: w.calm.ask(tool, p.name, String(v)) })),
      ],
      note: `${w.forecast(made)}. ${w.clock}`,
      how: { sources: [source], method: `${w.calm.how} ${said}.`, limits: w.calm.limits },
    },
    places: [p], topic: 'wind',
  };
}

function sun(q: Extract<SkyAsk, { is: 'sun' }>, d: Doing, p: Place): Told {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const now = Date.now();
  const s = J.sunDay(p.at, now, q.day);
  const next = J.sunDay(p.at, now, q.day + 1);
  const { rows: r } = w.sun;
  const length = s.rise !== null && s.set !== null && s.set > s.rise ? s.set - s.rise : null;
  const minutes = length === null ? 0 : Math.round(length / 60_000);
  const at = (v: number | null) => (v === null ? '—' : f.clock(v));
  const title = s.rise === null && s.set === null ? (s.up ? w.sun.up : w.sun.down)(p.name) : q.what === 'both' ? w.sun.both(p.name, at(s.rise), at(s.set)) : w.sun[q.what](p.name, at(q.what === 'set' ? s.set : s.rise));
  const asked = q.what === 'rise' ? s.rise : s.set;
  return {
    answer: {
      title, text: [q.day === 0 && asked !== null && asked < now && w.sun.was, w.sun.note].filter(Boolean).join(' '),
      rows: [
        ...(s.rise === null ? [] : [{ name: r.rise, value: at(s.rise) }]), { name: r.noon, value: `${at(s.noon.at)}, ${f.n(s.noon.elevation)}°` }, ...(s.set === null ? [] : [{ name: r.set, value: at(s.set) }]),
        ...(length === null ? [] : [{ name: r.length, value: w.sun.hours(f.n(Math.floor(minutes / 60)), f.n(minutes % 60)) }]),
        { name: q.day ? f.date(next.noon.at) : w.sun.tomorrow, value: `${at(next.rise)} — ${at(next.set)}` },
      ],
      note: w.clock,
      actions: [{ label: w.sun.see, icon: Sunset, run: () => void import('./show').then((m) => m.show(w.sun.seeAsk(p.name))) }],
      how: { sources: [{ name: 'Jafari Maps, sunAt' }], method: w.sun.how, limits: w.sun.note },
    },
    places: [p], topic: null,
  };
}

/** Nine floors: the usual house of a large town here. */
const HOUSE = 27;
function shade(q: Extract<SkyAsk, { is: 'shadow' }>, d: Doing, p: Place): Told {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const now = Date.now();
  const tall = q.height ?? HOUSE;
  const s = J.sunDay(p.at, now, q.day);
  // An hour that was said is of the clock of the reader.
  const at = q.hour === null ? (q.day ? s.noon.at : now) : new Date(now + q.day * DAY).setHours(Math.floor(q.hour), Math.round((q.hour % 1) * 60), 0, 0);
  const said = (x: NonNullable<ReturnType<typeof J.shadow>>) => [f.far(x.length), TOWARDS[d.lang][side(x.to)]!] as const;
  const x = J.shadow(tall, at, p.at);
  const from = Math.ceil((s.rise ?? s.noon.at - 6 * J.HOUR) / J.HOUR) * J.HOUR;
  const rows = Array.from({ length: 24 }, (_, i) => from + i * J.HOUR).filter((h) => h <= (s.set ?? s.noon.at + 6 * J.HOUR)).flatMap((h) => {
    const v = J.shadow(tall, h, p.at);
    return v ? [{ name: f.clock(h), value: w.shadow.row(...said(v)) }] : [];
  });
  return {
    answer: {
      title: x ? w.shadow.title(f.of(tall, 'm'), ...said(x), f.clock(at)) : w.shadow.night(p.name, f.clock(at)),
      text: [q.height === null && w.shadow.example, rows.length > 0 && w.shadow.text].filter(Boolean).join(' '), rows,
      note: `${p.name}. ${w.shadow.note} ${w.clock}`,
      how: { sources: [{ name: 'Jafari Maps, sunAt' }], method: w.shadow.how, ...(x && { steps: [{ name: '☉', value: `${f.n(x.elevation, 1)}°` }] }), limits: w.shadow.note },
    },
    places: [{ ...p, bounds: p.class === 'city' ? squareAround(p.at, 1.5) : p.bounds }], topic: null,
  };
}

const SLIPPERY: Record<J.Slip, string> = { high: '#e5484d', some: '#f2a33a', low: '#8fb8c4', none: '#2fb67c' };
const COURSE = 16;
async function ice(q: Extract<SkyAsk, { is: 'ice' }>, d: Doing, p: Place): Promise<Told> {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const now = Date.now();
  const day = (at: number) => dayTime(d.lang, at);
  const soon = (list: readonly J.Sky[]) => J.ice(list).filter((x) => x.at >= now - J.HOUR && x.at <= now + 1.5 * DAY);
  const worst = (list: ReturnType<typeof J.ice>) => list.reduce<(typeof list)[number] | null>((a, b) => (!a || J.SLIPS.indexOf(b.is) > J.SLIPS.indexOf(a.is) ? b : a), null);
  const value = (x: (typeof J.ice extends (...a: never[]) => infer A ? A : never)[number]) => [`${w.ice.is[x.is]}${x.why ? `: ${w.ice.why[x.why]}` : ''}`, f.deg(x.temperature)].join(', ');
  const how = (source: How['sources'][number]): How => ({ sources: [source], method: w.ice.how, limits: `${w.ice.limits} ${w.step}` });
  const title = (name: string, x: { is: J.Slip; at: number }) => (x.is === 'high' || x.is === 'some' ? w.ice.title[x.is](name, day(x.at)) : w.ice.title[x.is](name));
  if (!q.to) {
    const { hours, source, made } = await hoursAt(p, d);
    const list = soon(hours);
    const top = worst(list);
    if (!top) throw new NoData();
    return { answer: { title: title(p.name, top), text: `${w.ice.text} ${w.ice.limits}`, rows: list.map((x) => ({ name: day(x.at), value: value(x) })), note: `${w.forecast(made)}. ${w.clock}`, how: how(source) }, places: [p], topic: 'temperature' };
  }
  const to = await spotOf(q.to, d);
  if (!to) throw new NoData();
  const name = `${p.name} — ${to.name}`;
  const route = (await getRoute({ profile: 'car', points: [p.at, to.at], alternatives: 0, lang: d.lang, avoid: [] }, dataset(), d.signal).catch((e: unknown) => (isAbort(e) ? Promise.reject(e) : null)))?.routes[0];
  if (!route) return { answer: { title: w.ice.noWay(p.name, to.name), text: '' }, places: [p, to], topic: null };
  // Evenly along the road: a step of the grid of the model is about 25 km.
  const n = Math.max(2, Math.min(COURSE, Math.ceil(route.distance / 25_000) + 1));
  const stops: { at: LngLat; along: number }[] = [];
  let along = 0;
  route.geometry.forEach((g, i) => {
    if (i) along += haversine(route.geometry[i - 1]!, g);
    if (along >= (stops.length * route.distance) / (n - 1) - 1 || i === route.geometry.length - 1) if (stops.length < n) stops.push({ at: g, along });
  });
  const got = (await each(stops, 4, async (s) => ({ ...s, f: await forecastAt(s.at, d.signal) }))).flatMap((s) => {
    const x = s.f && worst(soon(skyHours(s.f)));
    return x ? [{ ...s, x, issued: s.f!.issued }] : [];
  });
  if (!got.length) throw new NoData();
  const [top] = [...got].sort((a, b) => J.SLIPS.indexOf(b.x.is) - J.SLIPS.indexOf(a.x.is));
  const issued = got[0]!.issued;
  const shapes: Overlay[] = [
    { type: 'line', coordinates: route.geometry, color: '#2563eb', width: 5, outline: { color: '#ffffff', width: 2 }, order: 18 },
    { type: 'points', coordinates: got.map((s) => s.at), colors: got.map((s) => SLIPPERY[s.x.is]), color: SLIPPERY.low, width: 18, outline: { color: '#ffffff', width: 2 }, order: 22 },
  ];
  return {
    answer: {
      title: title(name, top!.x), text: `${w.ice.route(f.n(got.length))} ${w.ice.text} ${w.ice.limits}`,
      rows: got.map((s) => ({ name: f.far(s.along), value: `${value(s.x)}, ${day(s.x.at)}`, place: { name: f.far(s.along), at: s.at, class: 'place', bounds: squareAround(s.at, 20), land: null } })),
      note: `${w.forecast(issued ? day(issued) : '')}. © OpenStreetMap`,
      how: how({ name: 'ECMWF', ...(issued && { at: issued }) }),
      view: () => createElement(Drawn, { shapes, keys: J.SLIPS.filter((s) => got.some((g) => g.x.is === s)).map((s) => ({ color: SLIPPERY[s], name: w.ice.is[s] })) }),
    },
    see: { points: route.geometry },
  };
}

const NEAR = 25;
/** Each is read by itself, so only the nearest are. */
const MOST_SENSORS = 12;
/** From the layer and not from the events: the feed has only the sensors that show bad air. */
async function sensorsNear(p: Place, d: Doing): Promise<{ position: LngLat; value: number; at: number }[]> {
  const layers = (catalogStore.get().catalog?.layers ?? []).filter((l) => l.theme === 'air' && l.geometry === 'point').map((l) => l.id);
  if (!layers.length) return [];
  let found: { source: string; id: string; m: number }[] = [];
  for (const km of [NEAR, NEAR / 4]) {
    const got = Object.entries(await calmly(() => getMarks({ dataset: dataset(), layers, bbox: squareAround(p.at, km * 2), zoom: 17, among: 1, beside: [], q: '', lang: d.lang }, d.signal), d.signal));
    found = got.flatMap(([source, x]) => x.marks.flatMap((m) => (m.id ? [{ source, id: m.id, m: haversine(p.at, m.at) }] : []))).filter((x) => x.m <= km * 1000);
    if (!got.some(([, x]) => x.truncated)) break;
  }
  const near = found.sort((a, b) => a.m - b.m).slice(0, MOST_SENSORS);
  const cards = await each(near, 4, (x) => getThing(x, d.lang, d.signal).catch((e: unknown) => (isAbort(e) ? Promise.reject(e) : null)));
  return cards.flatMap((c) => {
    const v = c?.props.find((x) => x.id === 'pm25')?.value;
    return c && typeof v === 'number' && c.observed !== null ? [{ position: c.position, value: v, at: c.observed }] : [];
  });
}
async function air(_: Extract<SkyAsk, { is: 'air' }>, d: Doing, p: Place): Promise<Told> {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const read = await sensorsNear(p, d);
  // Above this a sensor of this kind is broken or stands in an exhaust.
  const list = read.filter((e) => e.value >= 0 && e.value < 999 && e.at > Date.now() - DAY).map((e) => ({ e, m: haversine(p.at, e.position) })).sort((a, b) => a.m - b.m);
  if (!list.length) return { answer: { title: w.air.none(p.name), text: w.air.noneText, note: 'Sensor.Community' }, places: [p], topic: 'air' };
  const values = list.map((x) => x.e.value);
  const v = J.middle(values);
  const pm = (x: number) => f.of(x, 'µg/m³', x < 10 ? 1 : 0);
  const last = Math.max(...list.map((x) => x.e.at));
  return {
    answer: {
      title: w.air.title(p.name, pm(v)), text: [w.air.advice[J.breath(v)], w.air.sensors(f.n(list.length), f.far(list.at(-1)!.m)), list.length < 5 && w.air.few].filter(Boolean).join(' '),
      rows: [...(list.length > 1 ? [{ name: w.air.range, value: `${pm(Math.min(...values))} — ${pm(Math.max(...values))}` }] : []), { name: `${w.air.nearest}, ${f.far(list[0]!.m)}`, value: pm(values[0]!) }],
      note: w.air.note('Sensor.Community', dayTime(d.lang, last)),
      how: { sources: [{ name: 'Sensor.Community', at: last }], method: w.air.how, steps: list.slice(0, 10).map((x) => ({ name: f.far(x.m), value: pm(x.e.value) })), limits: w.air.limits },
    },
    places: [p], topic: 'air',
  };
}

const ISS = 25544;
async function pass(_: Extract<SkyAsk, { is: 'pass' }>, d: Doing, p: Place): Promise<Told> {
  const w = skyDict[d.lang];
  const say = passesDict[d.lang];
  const f = words(d.lang);
  const got = await getPasses(p.at, ISS, d.signal);
  if (!got || (!got.passes.length && got.outdated.length)) return { answer: { title: answersDict[d.lang].noData.title, text: got ? say.old : w.pass.off } };
  const { seen, rest } = sorted(got.passes.filter((x) => x.id === ISS), Date.now());
  const [first] = seen.length ? seen : rest;
  const when = (x: (typeof seen)[number]) => dayTime(d.lang, (told(x).start ?? x.highest).time);
  if (!first) return { answer: { title: w.pass.none(p.name), text: '' }, places: [p], topic: 'satellites' };
  const x = told(first);
  const forecast = seen.length ? await forecastAt(p.at, d.signal) : null;
  const near = forecast?.times.reduce((a, b) => (Math.abs(b.at - x.highest.time) < Math.abs(a.at - x.highest.time) ? b : a), forecast.times[0]!);
  const clouds = near && Math.abs(near.at - x.highest.time) <= 3 * J.HOUR ? near.values.clouds?.value : undefined;
  const text = x.start && x.end ? w.pass.text((side(x.start.azimuth) === side(x.end.azimuth) ? say.stays : say.way)(side(x.start.azimuth), side(x.end.azimuth)), say.heights[heightAt(x.highest.elevation)]!, f.n(Math.max(1, Math.round((x.end.time - x.start.time) / 60_000)))) : '';
  return {
    answer: {
      title: (seen.length ? w.pass.title : w.pass.unseen)(p.name, when(first)), text: [text, clouds !== undefined && w.pass.clouds(`${f.n(clouds)}${NB}%`)].filter(Boolean).join(' '),
      rows: [...seen, ...rest].sort((a, b) => a.highest.time - b.highest.time).slice(0, 8).map((v) => ({ name: when(v), value: `${v.eye ? w.pass.eye : w.pass.dark}, ${f.n(told(v).highest.elevation)}°` })),
      note: [got.source?.attribution, w.clock].filter(Boolean).join('. '),
      how: { sources: [{ name: got.source?.name ?? 'TLE' }], method: w.pass.how, limits: w.pass.limits },
    },
    places: [p], topic: 'satellites',
  };
}

/** The weather at every place of the user. */
export async function atAll(d: Doing, day: number): Promise<Told> {
  const w = skyDict[d.lang];
  const f = words(d.lang);
  const o = ofTable() ?? (await saved('any'));
  if (!o.list.length) return { answer: { title: w.all.none, text: w.all.noneText, own: true } };
  const now = Date.now();
  // By the clock of the reader: branches of one table stand in several zones.
  const from = day ? new Date(now + day * DAY).setHours(0, 0, 0, 0) : now - 3 * J.HOUR;
  const to = day ? from + DAY : now + DAY;
  const firsts = o.list.map((x) => x.at);
  const got = await weatherOf(firsts, from, to, ['temperature', 'gusts', 'precipitation'], d.signal);
  if (!got) throw new NoData();
  const rank = { danger: 0, watch: 1, calm: 2 };
  const all = o.list.flatMap((x, i) => {
    const v = got.hours[i] && outlook(got.hours[i]!);
    return v ? [{ x, v, rank: rank[strength(v)] }] : [];
  }).sort((a, b) => a.rank - b.rank || b.v.gusts + b.v.rain * 2 - (a.v.gusts + a.v.rain * 2));
  const bad = all.filter((x) => x.rank < 2).length;
  const colors = ['#e5484d', '#f2a33a', '#2fb67c'];
  const shapes: Overlay[] = [{ type: 'points', coordinates: all.map((a) => a.x.at), colors: all.map((a) => colors[a.rank]!), color: colors[2]!, width: 34, opacity: 0.4, order: 20 }];
  const missing = o.list.length - all.length;
  return { answer: {
    title: w.all.title(f.n(all.length), w.all.when[day]!), text: [bad ? w.all.bad(f.n(bad)) : w.all.fine, missing > 0 && w.all.unknown(f.n(missing))].filter(Boolean).join(' '),
    rows: all.slice(0, 100).map(({ x, v }) => ({ name: x.name, value: [`${f.deg(v.min)}…${f.deg(v.max)}`, `${w.all.gusts} ${f.of(v.gusts, 'm/s')}`, v.rain >= FALLS && `${v.snow > v.rain / 2 ? w.all.snow : w.all.rain} ${f.of(v.rain, 'mm', 1)}`].filter(Boolean).join(', '), place: { name: x.name, at: x.at, class: 'place', bounds: null, land: null, facts: [] } })),
    note: `${w.forecast('')}. ${w.all.note}`, own: true,
    how: { sources: [{ name: 'ECMWF' }], limits: `${w.step} ${w.all.note}` },
    actions: [{ label: w.all.csv, icon: Download, run: () => saveCsv(w.all.head, all.map(({ x, v }) => [x.name, v.min, v.max, v.gusts, +v.rain.toFixed(1)]), 'jafari-maps-weather', d.lang) }],
    view: () => createElement(Drawn, { shapes }),
  }, see: { points: firsts, most: 11 } };
}

/** Carries out what was made of a request; a failure is told in words. */
export async function tell(d: Doing, make: () => Promise<Told> | Told) {
  let said: Told;
  try {
    said = await make();
  } catch (e) {
    if (isAbort(e) || d.signal.aborted) throw e;
    if (e instanceof Missing) return d.run({ do: 'fly', places: [e.message], topic: null });
    if (!(e instanceof NoData)) console.error(e);
    return d.answer(answersDict[d.lang].noData);
  }
  if (d.signal.aborted) return;
  if (said.see) await d.tour([], null);
  d.answer(said.answer);
  if (said.see) {
    // On a phone the card measures itself first: the picture stands above it.
    await new Promise((r) => setTimeout(r, 120));
    return frame(d, said.see.points, said.see.most);
  }
  if (said.places?.length) await d.tour(said.places, said.topic ?? null);
}
const KINDS = { until, best, calm, sun, shadow: shade, ice, air, pass } as { [K in SkyAsk['is']]: (q: SkyAsk, d: Doing, p: Place) => Promise<Told> | Told };
export const carry = (d: Doing, q: SkyAsk) =>
  tell(d, async () => {
    const p = await spotOf(q.where, d);
    return p ? KINDS[q.is](q, d, p) : { answer: skyDict[d.lang].country };
  });
