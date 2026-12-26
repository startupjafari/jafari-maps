import type { Language, LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { Download, FileText } from 'lucide-react';
import { createElement } from 'react';
import { mineDict } from '../../i18n/nano-mine';
import { ownDict } from '../../i18n/nano-own';
import { dayTime, num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { catalogStore } from '../layers/store';
import { SHORT } from './answers';
import { eventName, find, type Place } from './facts';
import type { Hour, Outlook } from './judge';
import { check, type Checked, DAY, daysOf, firsts, kmOf, type Look, type Threat, type Threats, threats } from './mine-check';
import { AROUND, type Hazard, type Hit, HAZARDS } from './mine-events';
import MineOnMap, { type Marked } from './MineOnMap';
import { dataset, type Mine, type Objects, ofTable, saved } from './mine-objects';
import { type Ask, readColumns, type Sky } from './mine-read';
import { type Field, weatherOf } from './mine-weather';
import { choose, frameRows, troubleOf } from './own';
import { sameName } from './own-ask';
import { townNamed } from './own-find';
import { eventWords, farOf } from './mine-words';
import { own } from './own-store';
import { type Cell, saveCsv } from './own-save';
import { roleOf } from './own-table';
import { galeRing, near } from './mine-geo';
import type { Answer, Doing } from './turns';

const HOUR = 3_600_000;
const NB = '\u00A0';
const minus = (s: string) => s.replace('-', '\u2212');
export const words = (lang: Language) => mineDict[lang];
const degrees = (lang: Language, v: number, digits = 0) => minus(`${num(lang, digits ? v : Math.round(v) || 0, digits)}${NB}°C`);
export const placeOf = (m: Mine): Place => ({ name: m.name, at: m.at, class: 'place', bounds: null, land: null, facts: [] });
const upper = (s: string) => s && s[0]!.toUpperCase() + s.slice(1);

/** The same with how far it is. */
export function hitWords(h: Hazard, x: Hit, lang: Language): string {
  const d = words(lang);
  const km = farOf(lang, x.km);
  if (h === 'storms') return `${eventWords(h, x.event, lang)}: ${x.zone === 'wind' ? `${d.inWind}, ${d.centre(km)}` : x.zone === 'cone' ? `${d.inCone}, ${d.centre(km)}` : d.centre(km)}`;
  if (h === 'fires') return [km, x.n > 1 && d.points(x.n)].filter(Boolean).join(' · ');
  return [eventWords(h, x.event, lang), km, x.n > 1 && d.times(x.n)].filter(Boolean).join(' · ');
}
export function skyWords(o: Outlook, lang: Language): string {
  return [`${degrees(lang, o.min)}…${degrees(lang, o.max)}`, o.gusts >= 17 && `${num(lang, o.gusts)}${NB}${unitName('m/s', lang)}`, o.rain >= 5 && `${num(lang, o.rain)}${NB}${unitName('mm', lang)}`].filter(Boolean).join(', ');
}
/** Whose data these are and how old. */
export function sourceNote(c: Checked | null, lang: Language, forecast = false): string {
  const list = c ? c.known.sources : [];
  const who = [...new Set([...list.map((s) => SHORT[s.id] ?? s.attribution), ...(forecast ? ['ECMWF'] : [])])];
  // What came last says nothing of the others: the oldest of them is told.
  const at = Math.min(...HAZARDS.flatMap((h) => {
    const mine = list.filter((s) => s.kind === { quakes: 'earthquake', fires: 'fire', storms: 'storm', volcanoes: 'volcano', air: 'air' }[h]).flatMap((s) => s.fetched ?? []);
    return mine.length ? [Math.max(...mine)] : [];
  }));
  if (!who.length) return '';
  return Number.isFinite(at) ? words(lang).updated(who.join(', '), dayTime(lang, at)) : words(lang).updated(who.join(', '), dayTime(lang, Date.now()));
}

/** A line of an answer: also of its table and its report. */
export interface Line {
  object: number;
  value: string;
  /** For the table: what, how far, which event, when, from whom. */
  cells: [string, number | null, string, string, string];
  danger: boolean;
}
const cellsOf = (h: Hazard, x: Hit, lang: Language): Line['cells'] => {
  const e = x.event;
  return [words(lang).one[h], Math.round(x.km * 10) / 10, [eventWords(h, e, lang), h === 'quakes' && eventName(e, lang)].filter(Boolean).join(', '), e.at ? new Date(e.at).toISOString().slice(0, 16).replace('T', ' ') + ' UTC' : '', e.source];
};

interface Told {
  title: string;
  text: string;
  /** How it was counted and what it does not say: under the rows. */
  more: string;
  lines: Line[];
  note: string;
  /** What is seen of it on the map. */
  marked: Pick<Marked, 'events' | 'storms' | 'links'>;
}

/** Which objects are asked about, narrowed down by the columns of the table; or what is said instead. */
export async function objectsFor(ask: Ask, text: string, lang: Language): Promise<{ objects: Objects; said: string } | { answer: Answer }> {
  const d = words(lang);
  const file = ask.of === 'any' && !!own.get().table;
  if (!file) {
    const objects = await saved(ask.of);
    if (!objects.list.length) return { answer: { title: d.nothing, text: [d.nothingText, objects.heavy > 0 && d.heavy(num(lang, objects.heavy))].filter(Boolean).join(' '), own: true } };
    // What cannot be checked is said, not left out.
    if (ask.rest) return { answer: { title: d.noColumns(ask.rest), text: d.noColumnsText, own: true } };
    return { objects, said: '' };
  }
  const { table, spots, shown, picked, name } = own.get();
  own.set({ choice: null, card: null });
  const read = readColumns(ask.rest, table!, picked);
  if (read && !('query' in read)) return { answer: troubleOf(read, table!, name, text, lang) };
  const among = /(?<!\p{L})(?:из них|среди них|из этих|олардың ішінде|олардың ішінен|among them|of them|of these)(?!\p{L})/iu.test(text);
  const base = (among && shown) || table!.cells.map((_, i) => i);
  const chosen = read ? choose(read.query, table!, spots, base, null, lang) : { rows: base, said: '' };
  if (!chosen.rows.length) return { answer: { title: ownDict[lang].a.nothing, text: ownDict[lang].a.nothingText(chosen.said), note: ownDict[lang].a.file(name), own: true } };
  const objects = ofTable(chosen.rows)!;
  return objects.list.length ? { objects, said: chosen.said } : { answer: { title: d.notPlaced, text: d.notPlacedText, own: true } };
}

const lookOf = (a: Ask): Look => ({ km: a.km, days: a.days, magnitude: a.magnitude, zone: a.zone });

function toldNear(ask: Ask, o: Objects, c: Checked, lang: Language): Told {
  const d = words(lang);
  const look = lookOf(ask);
  const all = o.list.length;
  const by = new Map<number, { h: Hazard; x: Hit }[]>();
  for (const h of ask.hazards) for (const x of c.hits.get(h) ?? []) by.set(x.object, [...(by.get(x.object) ?? []), { h, x }]);
  const list = [...by].map(([object, xs]) => ({ object, xs: xs.sort((a, b) => a.x.km - b.x.km) })).sort((a, b) => a.xs[0]!.x.km - b.xs[0]!.x.km);
  const [only] = ask.hazards;
  const one = ask.hazards.length === 1 ? only! : null;
  const unknown = ask.hazards.filter((h) => !c.known.known.includes(h));
  const lines = list.map(({ object, xs }): Line => ({ object, value: xs.map(({ h, x }) => (one || h === 'quakes' || h === 'storms' ? '' : `${d.one[h]}, `) + hitWords(h, x, lang)).join('; '), cells: cellsOf(xs[0]!.h, xs[0]!.x, lang), danger: false }));
  const rules = ask.hazards.filter((h) => !unknown.includes(h)).map((h) => (h === 'storms' ? (ask.zone ? d.zoneRule : d.rule.storms(farOf(lang, kmOf(h, look)))) : d.rule[h](farOf(lang, kmOf(h, look)), d.days(daysOf(h, look)))));
  const blind = c.storms.filter((s) => !s.gale).map((s) => eventName(s.event, lang));
  let nearest = '';
  if (ask.zone && !lines.length && c.storms.length) {
    const h = near(firsts(o), c.storms.map((s) => s.event.position), 20_000).sort((a, b) => a.km - b.km)[0];
    if (h) nearest = d.nearestStorm(eventName(c.storms[h.event]!.event, lang) || d.one.storms, farOf(lang, h.km), o.list[h.object]!.name);
  }
  const calm = ask.hazards.includes('storms') && c.known.known.includes('storms') && !c.storms.length && one === 'storms';
  const title = lines.length ? `${ask.zone && one ? d.zone : one ? d.near[one] : d.several}: ${d.of(lines.length, all)}` : unknown.length === ask.hazards.length ? d.noData(unknown.map((h) => d.names[h]).join(', ')) : calm ? d.noStorms : ask.zone && one ? d.noZone : one ? d.none[one] : d.noneSeveral;
  return {
    title,
    text: [
      unknown.length === ask.hazards.length ? d.noDataText : '',
      nearest,
      !lines.length && !calm && rules.join(' '),
      look.magnitude !== null && d.magnitude(num(lang, look.magnitude, 1)),
      !lines.length && unknown.length < ask.hazards.length && d.checked(d.objects(all)),
      blind.length > 0 && (lines.length > 0 || nearest) && d.noRadius(blind.join(', ')),
      unknown.length > 0 && unknown.length < ask.hazards.length && d.unknown(unknown.map((h) => d.names[h]).join(', ')),
      !c.whole && d.partial,
    ].filter(Boolean).join(' '),
    more: lines.length ? rules.join(' ') : '',
    lines,
    note: sourceNote(c, lang),
    marked: { events: list.flatMap(({ xs }) => xs.map(({ h, x }) => ({ of: h, event: x.event }))), storms: ask.hazards.includes('storms') ? c.storms : [], links: list.flatMap(({ object, xs }) => xs.slice(0, 1).map(({ x }): [LngLat, LngLat] => [o.list[object]!.at, x.event.position])) },
  };
}

export function toldThreats(o: Objects, r: Threats, lang: Language): Told {
  const d = words(lang);
  const by = new Map<number, Threat[]>();
  for (const x of r.list) by.set(x.object, [...(by.get(x.object) ?? []), x]);
  const order = (x: Threat) => (x.rank === 'danger' ? 0 : 1);
  const list = [...by].map(([object, xs]) => ({ object, xs: xs.sort((a, b) => order(a) - order(b) || (a.hit?.km ?? 0) - (b.hit?.km ?? 0)) })).sort((a, b) => order(a.xs[0]!) - order(b.xs[0]!) || b.xs.length - a.xs.length);
  const danger = list.filter((x) => x.xs[0]!.rank === 'danger').length;
  const say = (x: Threat) => (x.hit ? `${x.of === 'quakes' || x.of === 'storms' ? '' : `${d.one[x.of as Hazard]}, `}${hitWords(x.of as Hazard, x.hit, lang)}` : skyWords(x.weather!, lang));
  const unknown = [...HAZARDS.filter((h) => !r.checked.known.known.includes(h)).map((h) => d.names[h]), ...(r.weather ? [] : [d.noForecast.toLowerCase()])];
  const lines = list.map(({ object, xs }): Line => ({
    object,
    value: `${xs[0]!.rank === 'danger' ? d.danger : d.watch}: ${xs.map(say).join('; ')}`,
    cells: xs[0]!.hit ? cellsOf(xs[0]!.of as Hazard, xs[0]!.hit, lang) : [skyWords(xs[0]!.weather!, lang), null, '', '', 'ecmwf-forecast'],
    danger: xs[0]!.rank === 'danger',
  }));
  const hits = r.list.filter((x) => x.hit);
  return {
    title: lines.length ? d.threat(danger, lines.length - danger, o.list.length) : d.threatNone,
    text: [lines.length > 0 && d.threatText(danger, lines.length - danger), unknown.length > 0 && d.unknown(unknown.join(', ')), !r.checked.whole && d.partial, r.weather && !r.weather.whole && d.hoursMissing].filter(Boolean).join(' '),
    more: `${d.threatRule(r.checked.known.known.map((h) => `${d.names[h]} (${farOf(lang, AROUND[h].km)})`).join(', '), !!r.weather)} ${d.limits}`,
    lines,
    note: sourceNote(r.checked, lang, !!r.weather),
    marked: { events: hits.map((x) => ({ of: x.of as Hazard, event: x.hit!.event })), storms: r.checked.storms, links: hits.map((x): [LngLat, LngLat] => [o.list[x.object]!.at, x.hit!.event.position]) },
  };
}

const FIELD: Record<Sky['of'], Field[]> = { below: ['temperature'], above: ['temperature'], gusts: ['gusts'], rain: ['precipitation'], snow: ['precipitation', 'temperature'] };
async function toldSky(sky: Sky, day: number, o: Objects, lang: Language, signal: AbortSignal): Promise<Told> {
  const d = words(lang);
  const midnight = new Date();
  midnight.setHours(0, 0, 0, 0);
  // By the clock of whoever asks; the days before and after a change of the clock are not 24 hours long.
  const at = (n: number) => new Date(midnight.getFullYear(), midnight.getMonth(), midnight.getDate() + n).getTime();
  const [from, to] = day ? [at(day), at(day + 1) - 1] : [Date.now() - 3 * HOUR, Date.now() + DAY];
  const w = await weatherOf(firsts(o), from, to, FIELD[sky.of], signal);
  const none = { events: [], storms: [], links: [] };
  if (!w) return { title: d.noForecast, text: d.noForecastText, more: '', lines: [], note: '', marked: none };
  const values = w.hours.map((hours) => {
    if (!hours) return null;
    const of = (get: (h: Hour) => number | null) => hours.flatMap((h) => get(h) ?? []);
    const temperatures = of((h) => h.temperature);
    if (sky.of === 'below') return temperatures.length ? Math.min(...temperatures) : null;
    if (sky.of === 'above') return temperatures.length ? Math.max(...temperatures) : null;
    if (sky.of === 'gusts') return of((h) => h.gusts).length ? Math.max(...of((h) => h.gusts)) : null;
    const fallen = hours.filter((h) => h.rain !== null && (sky.of === 'rain' || (h.temperature ?? 9) <= 1));
    return of((h) => h.rain).length ? fallen.reduce((s, h) => s + h.rain!, 0) : null;
  });
  const say = (v: number) => (sky.of === 'below' || sky.of === 'above' ? degrees(lang, v, 1) : sky.of === 'gusts' ? `${num(lang, v, 1)}${NB}${unitName('m/s', lang)}` : `${num(lang, v, 1)}${NB}${unitName('mm', lang)}`);
  const limit = sky.of === 'below' || sky.of === 'above' ? degrees(lang, sky.than, Number.isInteger(sky.than) ? 0 : 1) : say(sky.than);
  const low = sky.of === 'below';
  const ranked = values.flatMap((v, object) => (v === null ? [] : [{ v, object }])).sort((a, b) => (low ? a.v - b.v : b.v - a.v));
  const fits = ranked.filter(({ v }) => (low ? v < sky.than : sky.of === 'above' ? v > sky.than : v >= sky.than));
  const first = ranked[0];
  if (!first) return { title: d.noForecast, text: d.noForecastText, more: '', lines: [], note: '', marked: none };
  const when = upper(d.day[day]!);
  return {
    title: fits.length ? `${d.sky[sky.of](limit, when)} — ${d.of(fits.length, o.list.length)}` : d.skyNone,
    text: [!fits.length && `${d.sky[sky.of](limit, when)} — ${d.of(0, o.list.length)}.`, d.is(d.extreme[sky.of], o.list[first.object]!.name, say(first.v)), !w.whole && d.hoursMissing].filter(Boolean).join(' '),
    more: `${d.forecast} ${d.cells}`,
    lines: fits.map(({ v, object }) => ({ object, value: say(v), cells: [`${d.sky[sky.of](limit, when)}`, null, say(v), '', 'ecmwf-forecast'], danger: false })),
    note: d.updated('ECMWF', dayTime(lang, issued())),
    marked: none,
  };
}
const issued = () => catalogStore.get().catalog?.layers.find((l) => l.raster?.times.length && (l.raster.field ?? l.raster.layer) === 'temperature')?.time?.fetched ?? Date.now();

async function toldClosest(ask: Ask, o: Objects, d: Doing): Promise<Told & { centre?: Place }> {
  const { lang, signal } = d;
  const w = words(lang);
  const none = { events: [], storms: [], links: [] };
  const { table } = own.get();
  const city = table ? roleOf(table, 'city') : -1;
  const known = city < 0 ? [] : [...new Set(table!.cells.map((r) => String(r[city] ?? '')))].filter((v) => v && sameName(ask.place.toLowerCase(), v.toLowerCase()));
  const id = dataset();
  const town = id ? await townNamed(ask.place, known, lang, id, signal) : null;
  const to = town ? { name: town.name, at: town.at, class: 'city', bounds: null, land: null } : await find(ask.place, lang, null, signal);
  if (!to) return { title: w.noPlace(ask.place), text: w.noPlaceText, more: '', lines: [], note: '', marked: none };
  // Every object by the point of it that is nearest.
  const best = new Map<number, number>();
  for (const h of near(o.points, [to.at], 21_000)) best.set(o.of[h.object]!, Math.min(best.get(o.of[h.object]!) ?? Infinity, h.km));
  const ranked = [...best].map(([object, km]) => ({ object, km })).sort((a, b) => a.km - b.km);
  const some = ranked.slice(0, Math.max(ask.n, 5));
  const [first] = some;
  return {
    title: w.closest(to.name, o.list[first!.object]!.name, farOf(lang, first!.km)),
    text: w.closestText(w.objects(o.list.length)),
    more: '',
    lines: some.map(({ object, km }) => ({ object, value: farOf(lang, km), cells: [to.name, Math.round(km * 10) / 10, '', '', ''], danger: false })),
    note: '',
    marked: { ...none, links: [[o.list[first!.object]!.at, to.at]] },
    centre: to,
  };
}

/** What else is said of the objects themselves. */
const extras = (o: Objects, lines: readonly Line[], said: string, lang: Language) => {
  const d = words(lang);
  const rough = lines.filter((l) => o.list[l.object]!.rough).length;
  return [said && d.condition(said), rough > 0 && d.rough(num(lang, rough)), o.off > 0 && d.off(num(lang, o.off)), o.heavy > 0 && d.heavy(num(lang, o.heavy))].filter(Boolean).join(' ');
};
const MOST_ROWS = 100;

/** An answer with its picture on the map, its table and its report. */
export function show(o: Objects, told: Told, said: string, lang: Language): Answer {
  const d = words(lang);
  const { name } = own.get();
  const text = [told.text, extras(o, told.lines, said, lang)].filter(Boolean).join(' ');
  const from = o.from === 'file' ? d.file(name) : d.saved;
  const note = [told.note, from].filter(Boolean).join('. ');
  const marked: Marked = { ...told.marked, objects: told.lines.map((l) => ({ at: o.list[l.object]!.at, danger: l.danger, own: o.from === 'file' })) };
  return {
    title: told.title,
    text,
    rows: told.lines.slice(0, MOST_ROWS).map((l) => ({ name: o.list[l.object]!.name, value: l.value, place: placeOf(o.list[l.object]!) })),
    note,
    own: true,
    ...(told.lines.length > 0 && {
      actions: [
        { label: d.pdf, icon: FileText, run: () => void paper(o, told, [text, told.more].filter(Boolean).join(' '), note, lang) },
        { label: d.csv, icon: Download, run: () => csv(o, told, lang) },
      ],
    }),
    view: () => createElement(MineOnMap, { marked, more: told.more }),
  };
}

function csv(o: Objects, told: Told, lang: Language) {
  const c = words(lang).columns;
  const { table, name } = own.get();
  const added = [c.what, c.km, c.event, c.at, c.source];
  const [head, body]: [string[], Cell[][]] =
    o.from === 'file' && table
      ? [[...table.columns.map((x) => x.title), ...added], told.lines.map((l) => [...table.cells[o.list[l.object]!.row!]!, ...l.cells])]
      : [[c.name, c.lat, c.lon, ...added], told.lines.map((l) => [o.list[l.object]!.name, o.list[l.object]!.at[1], o.list[l.object]!.at[0], ...l.cells])];
  saveCsv(head, body, `${(o.from === 'file' ? name.replace(/\.[^.]*$/, '') : 'jafari-maps')}-${told.lines.length}`, lang);
}

async function paper(o: Objects, told: Told, text: string, note: string, lang: Language) {
  const d = words(lang);
  const done = toast(d.making);
  try {
    const { savePaper } = await import('../report/paper');
    const list = told.lines.slice(0, 1000);
    await savePaper({
      lang, title: told.title, sub: o.from === 'file' ? d.file(own.get().name) : d.saved,
      blocks: [{ text }, { heading: d.paper.list, rows: list.map((l) => ({ name: o.list[l.object]!.name, value: l.value, level: l.danger ? 'danger' : null })) }, ...(told.lines.length > list.length ? [{ text: d.paper.more(num(lang, told.lines.length - list.length)) }] : [])],
      sources: [note, '© OpenStreetMap'], limits: told.more.includes(d.limits) ? '' : d.limits,
    });
    done();
    toast(d.made);
  } catch (e) {
    console.error('The report was not made:', e);
    done();
    toast(d.failed, { tone: 'error' });
  }
}

/** The whole way from what was asked to the answer and the picture. */
export async function carryMine(ask: Ask, d: Doing) {
  const { lang, signal } = d;
  const got = await objectsFor(ask, d.text, lang);
  if (signal.aborted) return;
  if ('answer' in got) return d.answer(got.answer);
  const { objects: o, said } = got;
  let told: Told;
  let centre: Place | undefined;
  if (ask.is === 'closest') ({ centre, ...told } = await toldClosest(ask, o, d));
  else if (ask.is === 'threat') told = toldThreats(o, await threats(o, lang, signal), lang);
  else if (ask.sky) {
    told = await toldSky(ask.sky, ask.day, o, lang, signal);
    if (ask.hazards.length && told.lines.length) {
      // Both have to be true: the weather leaves fewer to be asked about.
      const kept = told.lines.map((l) => l.object);
      const sky = told;
      const first = firsts(o);
      const some: Objects = { ...o, list: kept.map((i) => o.list[i]!), points: kept.map((i) => first[i]!), of: kept.map((_, i) => i), areas: [] };
      const more = toldNear(ask, some, await check(some, ask.hazards, lookOf(ask), lang, signal), lang);
      told = { ...more, text: `${sky.title}. ${more.text}`, more: `${more.more} ${sky.more}`, lines: more.lines.map((l) => ({ ...l, object: kept[l.object]!, value: `${sky.lines[l.object]!.value}; ${l.value}` })), note: [more.note, sky.note].join('. ') };
    }
  } else told = toldNear(ask, o, await check(o, ask.hazards, lookOf(ask), lang, signal), lang);
  if (signal.aborted) return;
  const seen = told.lines.map((l) => o.list[l.object]!);
  if (o.from === 'file') own.set({ shown: seen.length ? seen.map((x) => x.row!) : null });
  d.answer(show(o, told, said, lang));
  // The affected ones; and what threatens them when it is not on the other side of the Earth.
  const around = told.marked.links.slice(0, 300).flat();
  const rings = ask.zone && seen.length ? told.marked.storms.flatMap((x) => [...(x.gale ? galeRing(x.gale, x.event.position) : []), ...(x.cone ?? []).flat(2)]) : [];
  const frame = [...rings, ...(seen.length ? seen : o.list).map((x) => x.at), ...(ask.is === 'closest' && centre ? [centre.at] : ask.km !== null && ask.km > 1500 ? [] : around)];
  frameRows(frame);
}
