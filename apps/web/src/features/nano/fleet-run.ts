import type { Language, LngLat } from '@jafari/maps';
import { Copy, FileDown, FileText } from 'lucide-react';
import { createElement } from 'react';
import { toast } from '@jafari/maps-ui';
import { t } from '../../i18n';
import { type FleetDict, fleetDict } from '../../i18n/nano-fleet';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { unitName } from '../../i18n/units';
import { api, ApiError, isAbort, nearestSettlement } from '../../lib/api';
import { datasets } from '../../lib/data';
import { boundsOf, haversine } from '../../lib/geo';
import { canEditLayers, session } from '../../lib/session';
import { copy, download } from '../../lib/share';
import { type Fix, getDevices, getLatest, getSettings, getTrack, type LatestDevice, type Track } from '../command/tracks';
import { eachOf, type Point } from './day-find';
import { clockAt } from './day-plan';
import { matrixOf, MOST } from './day-roads';
import { type Place, squareAround } from './facts';
import { FleetLinks, FleetView, LinkMade } from './FleetView';
import { fromLine, type Sum, sumOf, visitsOf } from './fleet-sum';
import type { FleetAsk, Span } from './fleet-words';
import { toCsv } from './own-table';
import { placesOf, startOf } from './road-ends';
import { look } from './road-run';
import { road } from './road-store';
import { nano } from './store';
import type { Answer, Doing } from './turns';

const MINUTE = 60_000;
const DAY = 86_400_000;
/** The clock of the reader: it is their vehicle and their day. */
const hours = (ms: number) => -new Date(ms).getTimezoneOffset() / 60;
export const clock = (ms: number) => clockAt(ms, hours(ms));
const stamp = (ms: number) => new Date(ms + hours(ms) * 3_600_000).toISOString().slice(0, 16).replace('T', ' ');
/** With its day, unless that is clear. */
const when = (ms: number, span: Span) => (span === 'today' || span === 'yesterday' ? clock(ms) : `${stamp(ms).slice(8, 10)}.${stamp(ms).slice(5, 7)} ${clock(ms)}`);

function spanOf(s: Span, now = Date.now()): [number, number] {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  if (s === 'today') return [midnight, now];
  if (s === 'yesterday') return [new Date(midnight - DAY / 2).setHours(0, 0, 0, 0), midnight];
  return [now - (s === 'week' ? 7 : 30) * DAY, now];
}
const placeOf = (name: string, at: LngLat): Place => ({ name, at, class: 'place', bounds: squareAround(at, 1.2), land: null });
export const titleOf = (d: { id: string; name: string }) => d.name || d.id;

const plain = (s: string) => s.toLowerCase().replace(/ё/g, 'е').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
/** The devices that the words name: whole words only, "Газель 7" is not "Газель 77". */
export function namedIn<T extends { id: string; name: string }>(text: string, devices: readonly T[]): T[] {
  const words = ` ${plain(text)} `;
  // What is in brackets nobody says: "Газель 7 (Алматы)".
  const hit = devices.filter((d) => [d.name, d.name.replace(/\([^)]*\)/g, ' '), d.id].some((n) => plain(n) && words.includes(` ${plain(n)} `)));
  // "Газель 7 Алматы" was named, not also "Газель".
  return hit.filter((d) => !hit.some((x) => x !== d && plain(titleOf(x)).includes(plain(titleOf(d))) && plain(titleOf(x)).length > plain(titleOf(d)).length));
}

/** What stands in the way of an answer about vehicles; `null`: nothing. */
async function barred(d: Doing, w: FleetDict): Promise<Pick<Answer, 'title' | 'text'> | null> {
  if (!session.get().user) return w.signIn;
  return (await getSettings(d.signal)).enabled ? null : w.off;
}

export async function carry(d: Doing, ask: FleetAsk): Promise<void> {
  const w = fleetDict[d.lang];
  if (ask.kind === 'late') return (await import('./fleet-round')).late(d, ask.minutes);
  try {
    const no = await barred(d, w);
    if (no) return d.answer(no);
    await d.tour([], null);
    nano.set({ phase: 'looking' });
    if (ask.kind === 'where') await where(d, w);
    else if (ask.kind === 'near') await nearest(d, w, ask.to);
    else if (ask.kind === 'track') await track(d, w, ask.span);
    else if (ask.kind === 'report') await report(d, w, ask.span);
    else if (ask.kind === 'visits' || ask.kind === 'watch') await zone(d, w, ask);
    else if (ask.kind === 'off') await off(d, w, ask.live, ask.span);
    else if (ask.kind === 'link') await link(d, w, ask.to, ask.hours);
    else await links(d, w);
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    if (!(e instanceof ApiError)) throw e;
    d.answer(e.status === 401 ? w.signIn : e.status === 403 ? w.noRight : e.code === 'disabled' ? w.off : w.trouble);
  }
}

const speed = (f: Fix, lang: Language) => (f.speed === null ? null : `${num(lang, f.speed * 3.6)}\u00A0${unitName('km/h', lang)}`);
const names = (list: readonly string[]) => (list.length > 6 ? `${list.slice(0, 5).join(', ')} +${list.length - 5}` : list.join(', '));

async function latest(d: Doing): Promise<LatestDevice[]> {
  const { devices } = await getLatest(d.signal);
  const some = namedIn(d.text, devices);
  return some.length ? some : devices;
}

async function where(d: Doing, w: FleetDict) {
  const devices = await latest(d);
  if (!devices.length) return d.answer(w.empty);
  const dataset = datasets.get().current?.id;
  // The nearest town says more than numbers, but not of a hundred of them.
  const towns = await eachOf(devices.slice(0, 12), (x) => (dataset ? nearestSettlement(x.position, d.lang, dataset, d.signal).then((s) => s?.name ?? '', () => '') : Promise.resolve('')));
  if (d.signal.aborted) return;
  const state = (x: LatestDevice) => (x.stale ? w.silent(when(x.at, Date.now() - x.at < DAY ? 'today' : 'week')) : `${x.speed !== null && x.speed > 1 ? w.goes(speed(x, d.lang)!) : x.speed === null ? w.seen(clock(x.at)) : w.stands}`);
  const [fresh, old] = [devices.filter((x) => !x.stale), devices.filter((x) => x.stale)];
  d.answer({
    title: devices.length === 1 ? w.one(titleOf(devices[0]!), towns[0]!) : w.where(devices.length),
    text: w.whereText(names(fresh.map(titleOf)) || w.nobody, names(old.map(titleOf))),
    rows: devices.map((x, i) => ({ name: titleOf(x), value: [towns[i], state(x)].filter(Boolean).join(' · '), place: placeOf(titleOf(x), x.position) })),
    note: w.own,
    own: true,
    view: () => createElement(FleetView, { live: devices.map((x) => x.id), pins: [] }),
  });
  await look(d, devices.map((x) => x.position));
}

async function nearest(d: Doing, w: FleetDict, to: string | null) {
  const f = makeFormat(d.lang, t().units);
  let place: Point | null = null;
  if (to) {
    const r = await placesOf([to], d);
    if ('lost' in r) return d.answer(w.lost(r.lost.join(', ')));
    place = r.found[0]!;
  } else {
    const last = d.last?.places.at(-1);
    place = last ? { name: last.name, at: last.at } : null;
    if (!place) {
      const s = await startOf(null, d);
      if (s && !('lost' in s) && s.told) place = s.at;
    }
  }
  if (!place) return d.answer(w.noPlace);
  const all = await latest(d);
  if (!all.length) return d.answer(w.empty);
  const dataset = datasets.get().current?.id ?? '';
  // Of very many the nearest as the crow flies are asked about: the way is never shorter than that.
  const cars = all.toSorted((a, b) => haversine(a.position, place.at) - haversine(b.position, place.at)).slice(0, MOST - 1);
  const m = await matrixOf([...cars.map((c) => c.position), place.at], 'car', d.lang, dataset, d.signal, cars.length);
  if (d.signal.aborted) return;
  const list = cars.map((c, i) => ({ c, s: m.durations[i]?.[cars.length] ?? null, m: m.distances[i]?.[cars.length] ?? null })).toSorted((a, b) => (a.s ?? Infinity) - (b.s ?? Infinity));
  const best = list[0]!;
  if (best.s === null) return d.answer(w.nearNone);
  d.answer({
    title: w.near(titleOf(best.c), f.duration(best.s)),
    text: [w.nearText(place.name, f.distance(best.m!)), best.c.stale && w.nearOld(titleOf(best.c), when(best.c.at, 'week'))].filter(Boolean).join(' '),
    rows: list.map((x) => ({ name: titleOf(x.c), value: [x.s === null ? w.noWay : `${f.duration(x.s)} · ${f.distance(x.m!)}`, x.c.stale && w.silent(when(x.c.at, 'week'))].filter(Boolean).join(' · '), place: placeOf(titleOf(x.c), x.c.position) })),
    note: `${w.noTraffic} ${w.own}`,
    own: true,
    view: () => createElement(FleetView, { live: cars.map((x) => x.id), pins: [{ at: place.at, text: '', label: place.name, main: true }] }),
  });
  await look(d, [place.at, ...list.slice(0, 5).map((x) => x.c.position)]);
}

interface Told {
  id: string;
  name: string;
  track: Track;
  sum: Sum | null;
}
/** Tracks of the devices that were named, or of all. */
async function tracks(d: Doing, span: Span): Promise<Told[]> {
  const all = (await getDevices(d.signal)).filter((x) => x.last !== null);
  const some = namedIn(d.text, all);
  const [from, to] = spanOf(span);
  return eachOf(
    // Those that have been silent all the time have nothing to tell.
    (some.length ? some : all).filter((x) => some.length || x.last! >= from).slice(0, 60),
    async (x) => {
      const track = await getTrack(x.id, from, to, d.signal);
      return { id: x.id, name: titleOf(x), track, sum: sumOf(track.segments) };
    },
    3,
  );
}
const marks = (list: readonly Told[], w: FleetDict, f: ReturnType<typeof makeFormat>) => [
  w.own,
  list.some((x) => x.track.step > 1) && w.thinned(f.duration(Math.max(...list.map((x) => x.track.step)))),
  list.some((x) => x.track.more) && w.more,
].filter(Boolean).join(' ');

async function track(d: Doing, w: FleetDict, span: Span) {
  const f = makeFormat(d.lang, t().units);
  const all = await getDevices(d.signal);
  if (!all.length) return d.answer(w.empty);
  const some = namedIn(d.text, all);
  const one = some.length === 1 ? some[0]! : all.length === 1 ? all[0]! : null;
  if (!one) return d.answer({ ...w.which(w.span[span]), rows: (some.length ? some : all).slice(0, 30).map((x) => ({ name: titleOf(x), value: '', ask: w.askTrack(titleOf(x), w.spanWords[span]) })), own: true });
  const [from, to] = spanOf(span);
  const got = await getTrack(one.id, from, to, d.signal);
  const sum = sumOf(got.segments);
  if (d.signal.aborted) return;
  const name = titleOf(one);
  if (!sum) return d.answer(w.noTrack(name, w.span[span]));
  d.answer({
    title: w.track(name, w.span[span], f.distance(sum.metres)),
    text: [w.trackText(when(sum.first, span), when(sum.last, span), f.duration(sum.moving / 1000), f.duration(sum.standing / 1000)), sum.silent > MINUTE && w.silence(f.duration(sum.silent / 1000))].filter(Boolean).join(' '),
    rows: sum.stands.map((s) => ({ name: w.stop(when(s.from, span)), value: f.duration((s.to - s.from) / 1000), place: placeOf(w.stop(when(s.from, span)), s.at) })),
    note: marks([{ id: one.id, name, track: got, sum }], w, f),
    own: true,
    actions: [{ label: w.csv, icon: FileDown, run: () => download(`${name} ${stamp(from).slice(0, 10)}.csv`, toCsv(w.stopsSheet, standsOf([{ name, sum }]), d.lang === 'en' ? ',' : ';'), 'text/csv;charset=utf-8') }],
    view: () => createElement(FleetView, { track: got, name, pins: [] }),
  });
  await look(d, got.segments.flat().map((p) => p.position));
}

const standsOf = (list: readonly { name: string; sum: Sum | null }[]) =>
  list.flatMap(({ name, sum }) => (sum?.stands ?? []).map((s) => [name, stamp(s.from), stamp(s.to), Math.round((s.to - s.from) / MINUTE), +s.at[1].toFixed(6), +s.at[0].toFixed(6)]));

async function report(d: Doing, w: FleetDict, span: Span) {
  const f = makeFormat(d.lang, t().units);
  const list = (await tracks(d, span)).flatMap((x) => (x.sum ? [{ ...x, sum: x.sum }] : [])).sort((a, b) => b.sum.metres - a.sum.metres);
  if (d.signal.aborted) return;
  if (!list.length) return d.answer(w.reportNone(w.span[span]));
  const min = (ms: number) => Math.round(ms / MINUTE);
  const body = list.map(({ name, sum: s }) => [name, Math.round(s.metres / 100) / 10, min(s.moving), s.stands.length, min(s.standing), min(s.silent), s.fastest === null ? null : Math.round(s.fastest * 3.6), stamp(s.first), stamp(s.last)]);
  const by = d.lang === 'en' ? ',' : ';';
  const day = stamp(Date.now()).slice(0, 10);
  const title = w.report(w.span[span], f.distance(list.reduce((s, x) => s + x.sum.metres, 0)));
  const text = w.reportText(list.length, list[0]!.name, f.distance(list[0]!.sum.metres));
  const note = `${w.reportNote} ${marks(list, w, f)}`;
  d.answer({
    title, text, note,
    rows: list.map(({ name, sum: s }) => ({ name, value: w.row(f.distance(s.metres), f.duration(s.moving / 1000), num(d.lang, s.stands.length)), ask: w.askTrack(name, w.spanWords[span]) })),
    own: true,
    actions: [
      { label: w.pdf, icon: FileText, run: () => makePdf(w, () => ({ title, text, note, lang: d.lang, head: w.sheet, body, wide: [2.2, 1, 1, 0.9, 1, 1, 1.2, 1.5, 1.5], file: `${w.file} ${day}` })) },
      { label: w.csv, icon: FileDown, run: () => download(`${w.file} ${day}.csv`, toCsv(w.sheet, body, by), 'text/csv;charset=utf-8') },
      { label: w.stopsCsv, icon: FileDown, run: () => download(`${w.stopsFile} ${day}.csv`, toCsv(w.stopsSheet, standsOf(list), by), 'text/csv;charset=utf-8') },
    ],
    view: () => createElement(FleetView, { lines: list.map((x) => x.track.segments.map((s) => s.map((p) => p.position))), pins: [] }),
  });
  await look(d, list.flatMap((x) => x.track.segments.flat().map((p) => p.position)));
}
export function makePdf(w: FleetDict, sheet: () => import('./fleet-pdf').Sheet) {
  toast(w.making);
  import('./fleet-pdf').then((m) => m.savePdf(sheet())).then(() => toast(w.ready), (e: unknown) => (console.error(e), toast(w.failed, { tone: 'error' })));
}

/** A circle; corners enough to look like one. */
export const ring = (at: LngLat, metres: number): LngLat[] =>
  Array.from({ length: 65 }, (_, i) => {
    const a = (i / 64) * 2 * Math.PI;
    return [at[0] + (Math.cos(a) * metres) / (111_320 * Math.cos((at[1] * Math.PI) / 180)), at[1] + (Math.sin(a) * metres) / 111_320];
  });

async function zone(d: Doing, w: FleetDict, ask: Extract<FleetAsk, { kind: 'visits' | 'watch' }>) {
  const f = makeFormat(d.lang, t().units);
  const r = await placesOf([ask.place], d);
  if ('lost' in r) return d.answer(w.lost(r.lost.join(', ')));
  const { name, at } = r.found[0]!;
  // A town is some kilometres wide, an address is a yard: nobody has said it, so it is told.
  const metres = Math.min(100_000, Math.max(100, ask.metres ?? (/\d/.test(ask.place) ? 300 : 5000)));
  const shape = [[ring(at, metres)]];
  const pins = [{ at, text: '', label: name, main: true }];
  const note = `${ask.metres === null ? `${w.circle(f.distance(metres), name)} ` : ''}${w.own}`;
  if (ask.kind === 'watch') {
    const devices = await latest(d);
    if (!devices.length) return d.answer(w.empty);
    d.answer({
      title: w.watch(name), text: `${w.watchText(devices.length)} ${w.watchOff}`, note, own: true,
      view: () => createElement(FleetView, { live: devices.map((x) => x.id), zones: [shape], pins, watch: { name, inside: (p: LngLat, slack: number) => haversine(p, at) <= metres + slack } }),
    });
    return look(d, shape[0]![0]!);
  }
  const list = (await tracks(d, ask.span)).flatMap((x) => visitsOf(x.track.segments.flat(), (p, slack) => haversine(p, at) <= metres + slack).map((v) => ({ ...v, x })));
  if (d.signal.aborted) return;
  const span = w.span[ask.span];
  d.answer({
    title: list.length ? w.visits(name, list.length, span) : w.visitsNone(name, span),
    text: w.visitsText,
    rows: list.toSorted((a, b) => (a.in ?? 0) - (b.in ?? 0)).slice(0, 100).map((v) => ({ name: v.x.name, value: w.visit(v.in === null ? w.before : when(v.in, ask.span), v.out === null ? w.still : when(v.out, ask.span)), ask: w.askTrack(v.x.name, w.spanWords[ask.span]) })),
    note, own: true,
    view: () => createElement(FleetView, { zones: [shape], pins }),
  });
  await look(d, shape[0]![0]!);
}

/** Farther than this from the line it is another road, m: the width of a street and the error of a receiver are less. */
const ASIDE = 150;
async function off(d: Doing, w: FleetDict, live: boolean, span: Span) {
  const f = makeFormat(d.lang, t().units);
  const { route, points } = road.get();
  if (!route || points.length < 2) return d.answer(w.noRoute);
  const line = route.geometry;
  const pins = [points[0]!, points.at(-1)!].map((p, i) => ({ at: p.at, text: i ? 'B' : 'A', label: p.name }));
  const text = w.offText(f.distance(ASIDE));
  if (live) {
    const devices = await latest(d);
    if (!devices.length) return d.answer(w.empty);
    d.answer({ title: w.offWatch, text: `${text} ${w.watchOff}`, note: w.own, own: true, view: () => createElement(FleetView, { live: devices.map((x) => x.id), way: line, pins, watch: { name: null, inside: (p: LngLat, slack: number) => fromLine(p, line) <= ASIDE + slack } }) });
    return look(d, line);
  }
  const list = await tracks(d, span);
  if (d.signal.aborted) return;
  if (!list.some((x) => x.sum)) return d.answer(w.reportNone(w.span[span]));
  const box = boundsOf(line)!;
  const rows = list.flatMap((x) => {
    const out: { x: Told; from: number; to: number; far: number; at: LngLat; n: number }[] = [];
    let now: (typeof out)[number] | null = null;
    for (const p of x.track.segments.flat()) {
      // A day of another place is not a deviation from this way.
      const by = Math.abs(p.position[1] - (box[1] + box[3]) / 2) > box[3] - box[1] + 0.5 || Math.abs(p.position[0] - (box[0] + box[2]) / 2) > box[2] - box[0] + 0.5 ? 0 : fromLine(p.position, line);
      if (by <= ASIDE) now = null;
      else if (now) Object.assign(now, { to: p.at, n: now.n + 1, ...(by > now.far && { far: by, at: p.position }) });
      else out.push((now = { x, from: p.at, to: p.at, far: by, at: p.position, n: 1 }));
    }
    return out.filter((o) => o.n > 1);
  });
  d.answer({
    title: rows.length ? w.off1(rows.length) : w.off0(names(list.map((x) => x.name))),
    text,
    rows: rows.slice(0, 100).map((o) => ({ name: o.x.name, value: w.offRow(when(o.from, span), when(o.to, span), f.distance(o.far)), place: placeOf(o.x.name, o.at) })),
    note: marks(list, w, f), own: true,
    view: () => createElement(FleetView, { way: line, lines: list.map((x) => x.track.segments.map((s) => s.map((p) => p.position))), pins }),
  });
  await look(d, line);
}

// ------------------------------------------------------- links for customers --

export interface Link {
  id: string;
  device: string;
  device_name: string | null;
  name: string;
  to: LngLat;
  expires: string;
  arrived: string | null;
}
const LOCAL = /^(?:localhost|127\.|0\.0\.0\.0|\[::1\])/;

async function link(d: Doing, w: FleetDict, to: string, span: number | null) {
  if (!canEditLayers(session.get().user)) return d.answer(w.noRight);
  const all = await getDevices(d.signal);
  if (!all.length) return d.answer(w.empty);
  const some = namedIn(d.text, all);
  const car = some.length === 1 ? some[0]! : all.length === 1 ? all[0]! : null;
  if (!car) return d.answer(w.whichLink);
  // The name of the vehicle may stand where the place was looked for.
  const name = plain(to) === plain(titleOf(car)) ? '' : to;
  if (!name) return d.answer(w.noTo);
  const r = await placesOf([name], d);
  if ('lost' in r) return d.answer(w.lost(r.lost.join(', ')));
  const place = r.found[0]!;
  const made = await api<{ id: string; token: string; expires: string }>('/arrivals', { method: 'POST', body: { device: car.id, to: place.at, name: place.name, hours: Math.min(72, Math.max(1, span ?? 12)), profile: 'car', dataset: datasets.get().current?.id ?? null }, signal: d.signal });
  if (d.signal.aborted) return;
  // After the hash it is sent to no server and is in no log.
  const url = `${location.origin}${location.pathname}#arrival=${made.token}`;
  d.answer({
    title: w.link(place.name),
    text: w.linkText(titleOf(car), when(Date.parse(made.expires), 'week')),
    note: [LOCAL.test(location.host) && w.localOnly, w.linkNote].filter(Boolean).join(' '),
    own: true,
    actions: [{ label: w.copy, icon: Copy, run: () => void copy(url, w.copied) }],
    view: () => createElement(LinkMade, { url, live: [car.id], pins: [{ at: place.at, text: '', label: place.name, main: true }] }),
  });
  await look(d, [place.at, ...(await getLatest(d.signal)).devices.filter((x) => x.id === car.id).map((x) => x.position)]);
}

async function links(d: Doing, w: FleetDict) {
  if (!canEditLayers(session.get().user)) return d.answer(w.noRight);
  const list = await api<Link[]>('/arrivals', { signal: d.signal });
  if (d.signal.aborted) return;
  d.answer({ title: list.length ? w.linksTitle : w.linksNone, text: list.length ? w.linksText : '', own: true, view: () => createElement(FleetLinks, { links: list, lang: d.lang, until: (l: Link) => when(Date.parse(l.expires), 'week') }) });
}
