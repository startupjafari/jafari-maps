import type { Bounds, Language, LngLat } from '@jafari/maps';
import { className } from '../../i18n/classes';
import { nanoDict } from '../../i18n/nano';
import { type AnswersDict, answersDict } from '../../i18n/nano-answers';
import { howDict, type WayOf } from '../../i18n/nano-how';
import { mindDict } from '../../i18n/nano-mind';
import { dayTime, num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { unitName } from '../../i18n/units';
import { t } from '../../i18n';
import { knowDict } from '../../i18n/nano-know';
import { countriesWith, offsetsAt } from '../../lib/zones';
import { getElevations, getFeature, getRoute, isAbort, nearestSettlement, search } from '../../lib/api';
import { getForecast, getMarks, nameOf } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { distance, haversine } from '../../lib/geo';
import { frameOfShape, getBorders, type Indicator, newest, type Statistics, type Territory } from '../../lib/statistics';
import { type EventSource, getEventMarks, getFeed, getSummary, type Happening, type Kind, MOST, sum } from '../command/model';
import { catalogStore } from '../layers/store';
import { sky } from '../sky/store';
import { fieldOf, modelsOf } from '../weather/store';
import { CITIES, citiesOf, type City, GIANTS, GREATEST, isIn } from './cities';
import { countries, eventName, eventsNear, type Fact, factsOf, factText, find, forecastAt, isLake, isSummit, magnitude, peopleIn, peopleOf, type Place, squareAround, twice, WORLD_STATISTICS } from './facts';
import { isChosen } from './doubt';
import type { Told } from './known';
import { ahead, DANGERS, type Event, FALLS, type Hour, hoursOf, judge, type Known, outing, outlook, pack } from './judge';
import { forms, type Topic } from './plan';
import { type CityBy, continentIn, type Explained, type Measure, type Question, readQuestionText } from './questions';
import { nano } from './store';
import { SUMMITS, type Summit, summitOf } from './summits';
import type { Answer, Doing, Reader } from './turns';

/** What is said, and what the camera does meanwhile: over places, or a topic on the whole planet. */
interface Said {
  answer: Answer;
  /** The same with what takes longer to find out. */
  later?: Promise<Answer | undefined>;
  places?: Place[];
  topic?: Topic | null;
}
/** The map does not know the place. */
export class Missing extends Error {}
/** Too large for one number: a map of it says more. */
class Wide extends Error {
  constructor(
    readonly place: Place,
    readonly topic: Topic | null,
  ) {
    super(place.name);
  }
}
/** There are no such data on this server. */
class NoData extends Error {}

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const NB = '\u00A0';
const datasetId = () => datasets.get().current?.id ?? '';
const minus = (s: string) => s.replace('-', '−');
const degrees = (l: Language, v: number) => minus(`${num(l, Math.round(v) || 0)}${NB}°C`);
const amount = (l: Language, v: number, unit: string, digits = 0) => minus(`${num(l, v, digits)}${NB}${unitName(unit, l)}`);
const asPlace = (name: string, at: LngLat, cls = 'city'): Place => ({ name, at, class: cls, bounds: null, land: null });

// ------------------------------------------------------------------- places --
const plain = (s: string) => s.toLowerCase().replace(/ё/g, 'е').replace(/[’'.]/g, '').replace(/[-—\s]+/g, ' ').trim();
const ENDING = /^(|[аяуюеиыйь]|[ое][мй]|ая|ую|ов|а[мх]|ами|я[мх]|ями|и[юиея]|ы[хеем]|их)$/;
const KAZAKH = /(?:[ндт][ыі]ң|[ғгқкн][аеә]|н?[дт][ае]н?|н[ае]н|[ндт][ыі]|[дт][ае]ғы|[дт]егі)$/;
/** The same word but for its ending, and how much of an ending there is; `null`: another word. */
function alike(said: string, name: string): number | null {
  const [a, b] = [said.split(' '), name.split(' ')];
  if (a.length !== b.length) return null;
  let off = 0;
  for (const [i, x] of a.entries()) {
    const y = b[i]!;
    let same = 0;
    while (same < x.length && x[same] === y[same]) same++;
    const [r, s] = [x.slice(same), y.slice(same)];
    if (r || s) if (same < 3 || !ENDING.test(r) || !ENDING.test(s)) return null;
    off += r.length + s.length;
  }
  return off;
}
/** What people call countries, and the statistics do not. */
const CALLED: Record<string, string> = {
  'южная корея': 'KOR', 'корея': 'KOR', 'северная корея': 'PRK', 'сша': 'USA', 'америка': 'USA', 'ақш': 'USA', 'usa': 'USA', 'us': 'USA', 'america': 'USA', 'англия': 'GBR', 'британия': 'GBR', 'uk': 'GBR', 'britain': 'GBR', 'england': 'GBR',
  'эмираты': 'ARE', 'uae': 'ARE', 'бәә': 'ARE', 'кыргызстан': 'KGZ', 'голландия': 'NLD', 'юар': 'ZAF', 'белоруссия': 'BLR', 'тайланд': 'THA', 'бирма': 'MMR', 'south korea': 'KOR', 'north korea': 'PRK', 'корей республикасы': 'KOR', 'турция': 'TUR', 'turkey': 'TUR',
};
/** The country that is meant by a word in any of the cases. */
export function landIn(name: string, units: readonly Territory[]): Territory | null {
  const said = [...new Set([plain(name), plain(name).replace(KAZAKH, '')])];
  let best: { u: Territory; off: number } | null = null;
  const look = (u: Territory | undefined, called: string) => {
    for (const s of said) {
      const off = alike(s, plain(called));
      if (u && off !== null && off < (best?.off ?? 9)) best = { u, off };
    }
  };
  const lands = units.filter((u) => u.level === 'country');
  for (const u of lands) for (const n of Object.values(u.names)) if (n) look(u, n);
  for (const [n, code] of Object.entries(CALLED)) look(lands.find((u) => u.code === code), n);
  return (best as { u: Territory } | null)?.u ?? null;
}

const shapes = () => getBorders(WORLD_STATISTICS, datasetId()).catch(() => ({}) as Awaited<ReturnType<typeof getBorders>>);
export async function countryOf(name: string, lang: Language): Promise<Place | null> {
  const s = await countries();
  const land = s && landIn(name, s.units);
  if (!land) return null;
  return { name: land.names[lang] ?? name, at: land.at, class: 'country', bounds: frameOfShape((await shapes())[land.code]), land };
}
/** A city of the list by any of its names: quicker than the search, and sure. */
const cityOf = (name: string) => {
  const as = new Set(forms(name).map(plain));
  return CITIES.find((c) => Object.values(c.names).some((n) => as.has(plain(n))));
};
export async function placeOf(name: string, d: Doing): Promise<Place> {
  if (d.chosen?.place && isChosen(name, d.chosen)) return d.chosen.place;
  const summit = summitOf(name);
  if (summit) return summitPlace(summit, d);
  const city = cityOf(name);
  const p = (city && asPlace(city.names[d.lang], city.at)) ?? (await countryOf(name, d.lang)) ?? (await twice(() => find(name, d.lang, null, d.signal)));
  if (!p) throw new Missing(name);
  return p;
}
/** What was shown last, or what the map stands over. */
async function hereOf(d: Doing): Promise<Place> {
  const before = d.last?.places[0];
  if (before) return before;
  const at = d.map.camera().center;
  const town = await nearestSettlement(at, d.lang, datasetId(), d.signal).catch(() => null);
  return asPlace(town?.name && town.distance! < 30_000 ? town.name : answersDict[d.lang].here, at, 'place');
}
export const placeOr = (name: string | null, d: Doing) => (name ? placeOf(name, d) : hereOf(d));

export async function summitPlace(s: Summit, d: Doing): Promise<Place> {
  const [lon, lat] = s.at;
  const box: Bounds = [lon - 0.06, lat - 0.06, lon + 0.06, lat + 0.06];
  const hits = (await twice(() => search({ q: s.q, lang: d.lang, limit: 5, bbox: box, dataset: datasetId() }, d.signal))).filter((h) => isSummit(h) || h.class === 'viewpoint');
  const heights = await Promise.all(hits.slice(0, 3).map((h) => twice(() => getFeature(datasetId(), h.id, d.lang, h.position, d.signal)).then((c) => Number.parseFloat(c.attrs.ele ?? ''), (e) => (isAbort(e) ? Promise.reject(e) : NaN))));
  const height = Math.max(...heights.filter(Number.isFinite));
  return { ...asPlace(s.names[d.lang], s.at, 'peak'), height: Number.isFinite(height) ? height : null };
}
async function heightOf(p: Place, d: Doing): Promise<number> {
  const h = p.height ?? (datasets.get().current?.terrain ? (await twice(() => getElevations([p.at], datasetId(), d.signal)))[0] : null);
  if (h == null) throw new NoData();
  return h;
}

// ------------------------------------------------------------------ borders --
type Shape = LngLat[][][];
/** Whether a point is in a country; the border itself is simplified. */
export function inside([x, y]: LngLat, shape: Shape): boolean {
  return shape.some((polygon) => {
    let odd = false;
    for (const ring of polygon)
      for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
        const [ax, ay] = ring[i]!;
        const [bx, by] = ring[j]!;
        if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) odd = !odd;
      }
    return odd;
  });
}
const near = (p: LngLat, shape: Shape, km: number) => shape.some((g) => g.some((r) => r.some((v) => Math.abs(v[1] - p[1]) < km / 111 && haversine(v, p) <= km * 1000)));
/** All of a country, with what lies far away. */
function boxOf(shape: Shape, more = 0): Bounds {
  let [w, s, e, n] = [180, 90, -180, -90];
  for (const [ring] of shape) for (const [x, y] of ring ?? []) [w, s, e, n] = [Math.min(w, x), Math.min(s, y), Math.max(e, x), Math.max(n, y)];
  return w > e ? [-180, -85, 180, 85] : [Math.max(-180, w - more), Math.max(-85, s - more), Math.min(180, e + more), Math.min(85, n + more)];
}
/** Minutes ahead of UTC at a place, by the country it lies in; on the coast the nearest shore counts. */
export async function offsetAt(p: Place): Promise<number[]> {
  const all = await shapes();
  const own = (p.land && all[p.land.code]) || Object.values(all).find((s) => inside(p.at, s)) || Object.values(all).find((s) => near(p.at, s, 40));
  if (!own) return [];
  const inland = countriesWith((x) => inside(x, own));
  return offsetsAt(inland.length ? inland : countriesWith((x) => near(x, own, 40)), p.at, new Date());
}
export interface Area {
  box: Bounds;
  has(p: LngLat): boolean;
}
/** Where to count: a country within its borders and, for what happens in the sea, `coast` km around; another place as a circle of `km`. */
export async function areaOf(p: Place, km: number, coast = 0): Promise<Area> {
  const shape = p.land && (await shapes())[p.land.code];
  if (shape) return { box: boxOf(shape, coast / 60), has: (x) => inside(x, shape) || (coast > 0 && near(x, shape, coast)) };
  if (p.wide && p.bounds) {
    const [w, s, e, n] = p.bounds;
    return { box: p.bounds, has: ([lon, lat]) => lat >= s && lat <= n && ((lon >= w && lon <= e) || lon + 360 <= e) };
  }
  return { box: squareAround(p.at, km * 2), has: (x) => haversine(p.at, x) <= km * 1000 };
}
/** Fine enough for a group of marks to lie on one side of a border. */
const ZOOM = 9;

// ------------------------------------------------------------------ weather --
export interface Model {
  source: string;
  version: string;
  field: string;
  at: number;
}
/** The field of the model for the hours that go on now. */
function modelOf(by: Exclude<CityBy, 'people'>): Model | null {
  const [source, layers] = modelsOf(catalogStore.get().catalog?.layers ?? []).entries().next().value ?? [];
  const field = by === 'wind' ? 'wind' : by === 'rain' ? 'precipitation' : 'temperature';
  const l = layers?.find((x) => fieldOf(x) === field);
  const at = l?.raster?.times.find((x) => x.at >= Date.now() - 3 * HOUR)?.at;
  return source && l && at ? { source, version: l.raster!.version, field, at } : null;
}
/** One picture of numbers instead of a request for each of the cities. `grid`: that of the model, degrees, when the points stand on it: no more is asked for than there is. */
export async function fieldAt(m: Model, points: readonly LngLat[], signal: AbortSignal, grid?: number): Promise<(number | null)[]> {
  const [lons, lats] = [points.map((p) => p[0]), points.map((p) => p[1])];
  const box = [Math.max(-180, Math.min(...lons) - 1), Math.max(-85, Math.min(...lats) - 1), Math.min(180, Math.max(...lons) + 1), Math.min(85, Math.max(...lats) + 1)];
  const query = new URLSearchParams({ time: new Date(m.at).toISOString(), bbox: box.map((v) => +v.toFixed(5)).join(','), size: String(grid ? Math.max(16, Math.min(512, Math.round(Math.max(box[2]! - box[0]!, box[3]! - box[1]!) / grid) + 1)) : 512) });
  const res = await fetch(`/api/v1/sources/${encodeURIComponent(m.source)}/fields/${encodeURIComponent(m.version)}/${m.field}?${query}`, { signal, credentials: 'same-origin' });
  if (res.status !== 200) throw new NoData();
  const { readField } = await import('@jafari/maps');
  const f = readField(await res.arrayBuffer());
  const [w, s, e, n] = f.bounds;
  const at = (plane: Float32Array, c: number, r: number) => plane[Math.min(f.rows - 1, r) * f.columns + Math.min(f.columns - 1, c)]!;
  return points.map(([lon, lat]) => {
    const [x, y] = [((lon - w) / (e - w)) * (f.columns - 1), ((n - lat) / (n - s)) * (f.rows - 1)];
    const [c, r] = [Math.floor(x), Math.floor(y)];
    const values = f.planes.map((p) => (at(p, c, r) * (c + 1 - x) + at(p, c + 1, r) * (x - c)) * (r + 1 - y) + (at(p, c, r + 1) * (c + 1 - x) + at(p, c + 1, r + 1) * (x - c)) * (y - r));
    return values.every(Number.isFinite) ? Math.hypot(...values) * (values.length === 1 && values[0]! < 0 ? -1 : 1) : null;
  });
}

/** Who is meant: a country, a continent or all of the list. */
async function citiesIn(where: string | null, d: Doing): Promise<{ list: readonly City[]; name: string }> {
  const say = answersDict[d.lang];
  if (!where) return { list: CITIES, name: say.world };
  const part = continentIn(where);
  if (part) return { list: CITIES.filter((c) => isIn(c.land, part)), name: say.among[part] };
  // Without the list of countries it is not known which cities are there: that is not the same as few of them.
  if (!(await countries())) throw new NoData();
  const land = await countryOf(where, d.lang);
  return { list: land ? citiesOf(land.land!.code) : [], name: land?.name ?? where };
}
const rowsFor = (n: number, all: number) => Math.min(all, Math.max(5, n));

async function rankCities(q: Extract<Question, { is: 'cities' }>, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const say = answersDict[lang];
  const { list, name } = await citiesIn(q.where, d);
  if (list.length < 3) return { answer: { title: say.few.title, text: say.few.text } };
  if (q.by === 'people') return largest(list, name, q, d);
  const m = modelOf(q.by);
  if (!m) throw new NoData();
  const rough = await fieldAt(m, list.map((c) => c.at), signal);
  const sign = q.by === 'cold' ? 1 : -1;
  const leading = list.map((c, i) => ({ c, v: rough[i]! })).filter((x) => x.v !== null).sort((a, b) => sign * (a.v - b.v)).slice(0, Math.max(8, q.n + 3));
  // The picture is coarser than the model: the leading ones are asked for exactly.
  const exact = await Promise.all(leading.map(({ c }) => twice(() => getForecast(m.source, c.at, signal)).then((f) => f.times.find((x) => x.at === m.at)?.values[m.field]?.value ?? null, (e) => (isAbort(e) ? Promise.reject(e) : null))));
  const ranked = leading.map(({ c }, i) => ({ c, v: exact[i]! })).filter((x) => x.v !== null).sort((a, b) => sign * (a.v - b.v));
  const [first] = ranked;
  if (!first) throw new NoData();
  const text = (v: number) => (q.by === 'wind' ? amount(lang, v, 'm/s', 1) : q.by === 'rain' ? amount(lang, v, 'mm', 1) : minus(`${num(lang, v, 1)}${NB}°C`));
  const note = say.forecast(dayTime(lang, m.at));
  if (q.by === 'rain' && first.v < FALLS) return { answer: { title: say.dry, text: say.of(num(lang, list.length)), note } };
  const rows = ranked.slice(0, rowsFor(q.n, ranked.length)).map(({ c, v }) => ({ name: c.names[lang], value: text(v), place: asPlace(c.names[lang], c.at) }));
  return {
    answer: { title: `${say.cities[q.by]}: ${rows[0]!.name}, ${rows[0]!.value}`, text: [name, say.of(num(lang, list.length))].join('. '), rows, note },
    places: rows.slice(0, 3).map((r) => r.place),
    topic: q.by === 'wind' ? 'wind' : q.by === 'rain' ? 'rain' : 'temperature',
  };
}

/** Of the tag of the place itself; a city without it is not in the row. */
export async function residents(name: string, at: LngLat | null, d: Doing): Promise<{ n: number; place: Place } | null> {
  const box: Bounds | undefined = at ? [at[0] - 0.6, at[1] - 0.6, at[0] + 0.6, at[1] + 0.6] : undefined;
  const hits = await twice(() => search({ q: name, lang: d.lang, limit: 6, bbox: box, dataset: datasetId() }, d.signal));
  // Places of other sources ("o…") have no card and no tag.
  const hit = hits.find((h) => /^[nwr]\d/.test(h.id) && ['city', 'town', 'village', 'hamlet', 'suburb'].includes(h.class) && h.score > 0.78);
  if (!hit) return null;
  const card = await twice(() => getFeature(datasetId(), hit.id, d.lang, hit.position, d.signal), [404, 503]);
  const n = Number.parseInt((card.attrs.population ?? '').replace(/[\s,]/g, ''), 10);
  return n > 0 ? { n, place: { ...asPlace(hit.name || name, hit.position, hit.class), bounds: hit.bbox } } : null;
}
async function largest(list: readonly City[], where: string, q: { n: number }, d: Doing): Promise<Said> {
  const { lang } = d;
  const say = answersDict[lang];
  // Of a long list only the giants can be the largest, and most of them have no number on the map: they are measured by the same square.
  const world = list === CITIES;
  const wide = new Set(list.map((c) => c.land)).size > 1;
  const some = wide ? list.filter((c) => (world ? GREATEST : GIANTS).has(c.names.en)) : list;
  const found: { c: City; n: number }[] = [];
  for (let i = 0; i < some.length; i += 3)
    found.push(...(await Promise.all(some.slice(i, i + 3).map(async (c) => {
      const n = wide ? await peopleIn(c.at, 50, d.signal) : (await residents(c.names[lang], c.at, d))?.n;
      return n ? [{ c, n }] : [];
    }))).flat());
  // One that did not answer may be the largest.
  if (wide && found.length < some.length) throw new NoData();
  found.sort((a, b) => b.n - a.n);
  if (found.length < 3) throw new NoData();
  const rows = found.slice(0, rowsFor(q.n, found.length)).map(({ c, n }) => ({ name: c.names[lang], value: num(lang, n), place: asPlace(c.names[lang], c.at) }));
  return { answer: { title: `${say.cities.people}: ${rows[0]!.name}, ${rows[0]!.value}`, text: [where, say.of(num(lang, found.length))].join('. '), rows, note: wide ? say.squareNote : say.peopleNote }, places: rows.slice(0, 3).map((r) => r.place) };
}

const skyWord = (c: number | null, w: AnswersDict['weather']) => (c === null ? '' : c < 25 ? w.clear : c < 80 ? w.cloudy : w.overcast);
const dayAt = (at: number, lon: number) => Math.floor((at / HOUR + lon / 15) / 24);
async function weather(q: Extract<Question, { is: 'weather' }>, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const { weather: w, ...say } = answersDict[lang];
  const p = await placeOr(q.where, d);
  if (p.land) return weatherIn(p, q.day, d);
  if (p.wide) throw new Wide(p, q.about === 'all' ? 'weather' : q.about);
  const f = await forecastAt(p.at, signal);
  if (!f) throw new NoData();
  const now = Date.now();
  const all = hoursOf(f).filter((h) => h.at >= now - 3 * HOUR);
  const hours = q.day ? all.filter((h) => dayAt(h.at, p.at[0]) === dayAt(now, p.at[0]) + q.day) : all.filter((h) => h.at <= now + DAY + 3 * HOUR);
  const o = outlook(hours);
  const first = hours[0];
  if (!o || !first) throw new NoData();
  const line = (h: Hour) => [h.temperature === null ? '' : degrees(lang, h.temperature), h.wind === null ? '' : `${w.wind.toLowerCase()} ${amount(lang, h.wind, 'm/s')}`, (h.rain ?? 0) >= FALLS ? `${w.rain} ${amount(lang, h.rain!, 'mm', 1)}` : skyWord(h.clouds, w)].filter(Boolean).join(', ');
  const span = o.max - o.min < 1.5 ? degrees(lang, o.max) : w.from(degrees(lang, o.min), degrees(lang, o.max));
  const falls = o.rain >= FALLS ? `${w.rain} ${amount(lang, o.rain, 'mm', 1)}` : w.none;
  const day = q.day ? say.days[q.day]! : say.now;
  const yes = q.about === 'snow' ? o.snow >= FALLS : o.rain >= FALLS;
  const title =
    q.about === 'rain' ? `${yes ? w.rainYes : w.rainNo}: ${p.name}, ${say.days[q.day]}` : q.about === 'snow' ? `${yes ? w.snowYes : w.snowNo}: ${p.name}, ${say.days[q.day]}` : `${p.name}, ${day}: ${q.day ? span : line(first)}`;
  return {
    answer: { title, text: `${span[0]!.toUpperCase()}${span.slice(1)}, ${w.gusts} ${amount(lang, o.gusts, 'm/s')}, ${falls}.`, rows: hours.slice(0, 5).map((h) => ({ name: dayTime(lang, h.at), value: line(h) })), note: `${say.forecast(dayTime(lang, first.at))}. ${say.when.clock}` },
    places: [p],
    topic: q.about === 'rain' || q.about === 'snow' ? 'rain' : q.about === 'wind' ? 'wind' : 'temperature',
  };
}

/** A country has no weather of its own: its cities have. */
async function weatherIn(p: Place, day: number, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const { weather: w, ...say } = answersDict[lang];
  const list = citiesOf(p.land!.code).slice(0, 8);
  const now = Date.now();
  const found = (await Promise.all(list.map((c) => forecastAt(c.at, signal).then((f) => ({ c, o: f && outlook(day ? hoursOf(f).filter((h) => dayAt(h.at, c.at[0]) === dayAt(now, c.at[0]) + day) : hoursOf(f).filter((h) => h.at >= now - 3 * HOUR).slice(0, 1)) }))))).flatMap(({ c, o }) => (o ? [{ c, o }] : []));
  if (!found.length) return { answer: { title: say.cannot.title, text: say.risk.askCity }, places: [p] };
  const span = (a: number, b: number) => (b - a < 1.5 ? degrees(lang, b) : w.from(degrees(lang, a), degrees(lang, b)));
  return {
    answer: {
      title: `${p.name}, ${day ? say.days[day]! : say.now}: ${span(Math.min(...found.map((x) => x.o.min)), Math.max(...found.map((x) => x.o.max)))}`,
      text: say.of(num(lang, found.length)),
      rows: found.map(({ c, o }) => ({ name: c.names[lang], value: [span(o.min, o.max), o.rain >= FALLS ? `${w.rain} ${amount(lang, o.rain, 'mm', 1)}` : skyWord(o.clouds, w)].join(', '), place: asPlace(c.names[lang], c.at) })),
      note: say.forecast(dayTime(lang, now + day * DAY)),
    },
    places: [p],
    topic: 'temperature',
  };
}

// ---------------------------------------------------------------- countries --
interface Value {
  u: Territory;
  value: number;
  year: number;
}
/** Older than this it is not a number of today. */
const YEARS = 5;
/** The newest numbers of all countries; the area is counted of the population and its density. */
export function valuesOf(s: Statistics, by: Measure): { list: Value[]; indicator: Indicator } | null {
  const i = s.indicators.find((x) => x.id === (by === 'area' ? 'density' : by));
  const people = s.indicators.find((x) => x.id === 'population');
  if (!i) return null;
  const list = s.units
    .filter((u) => u.level === 'country')
    .flatMap((u): Value[] => {
      const v = newest(u, i);
      if (!v || v.year < i.years.at(-1)! - YEARS) return [];
      if (by !== 'area') return [{ u, ...v }];
      const n = people?.years.indexOf(v.year) ?? -1;
      const count = n < 0 ? null : u.values.population?.[n];
      return count && v.value > 0 ? [{ u, value: count / v.value, year: v.year }] : [];
    });
  return { list, indicator: i };
}
async function rankLands(q: Extract<Question, { is: 'lands' }>, d: Doing): Promise<Said> {
  const { lang } = d;
  const say = answersDict[lang];
  const s = await countries();
  const all = s && valuesOf(s, q.by);
  if (!all) throw new NoData();
  const list = all.list.filter((v) => !q.among || isIn(v.u.code, q.among)).sort((a, b) => (q.least ? a.value - b.value : b.value - a.value));
  if (list.length < 3) throw new NoData();
  const text = (v: Value) => (q.by === 'area' ? `${num(lang, v.value, v.value < 100 ? 1 : 0)}${NB}${t().units.km2}` : q.by === 'population' ? num(lang, v.value) : amount(lang, v.value, all.indicator.unit, all.indicator.decimals));
  const borders = await shapes();
  const rows = list.slice(0, rowsFor(q.n, list.length)).map((v) => {
    const name = v.u.names[lang] ?? v.u.code;
    return { name, value: text(v), place: { name, at: v.u.at, class: 'country', bounds: frameOfShape(borders[v.u.code]), land: v.u } as Place };
  });
  const years = list.slice(0, rows.length).map((v) => v.year);
  const [from, to] = [Math.min(...years), Math.max(...years)];
  return {
    answer: {
      title: `${say.lands[q.by][q.least ? 1 : 0]}: ${rows[0]!.name}, ${rows[0]!.value}`,
      text: [say.second(rows[1]!.name, rows[1]!.value), q.among && `${say.among[q.among]}.`, say.countries(num(lang, list.length)), q.by === 'area' && say.area].filter(Boolean).join(' '),
      rows,
      note: say.bank(from === to ? `${to}` : `${from}–${to}`),
    },
    places: rows.slice(0, 3).map((r) => r.place),
    topic: null,
  };
}

async function people(where: string, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const say = answersDict[lang];
  const p = await placeOf(where, d);
  const s = p.land && (await countries());
  const i = s && s.indicators.find((x) => x.id === 'population');
  if (p.land && i) {
    const now = newest(p.land, i);
    if (!now) throw new NoData();
    const old = p.land.values.population?.[i.years.indexOf(now.year - 10)];
    const rows = [now.year, now.year - 10, now.year - 20, now.year - 30].flatMap((y) => {
      const v = p.land!.values.population?.[i.years.indexOf(y)];
      return v ? [{ name: `${y}`, value: num(lang, v) }] : [];
    });
    return { answer: { title: say.peopleOf(p.name, num(lang, now.value)), text: old ? say.growth(`${now.year - 10}`, num(lang, old)) : '', rows, note: say.bank(`${now.year}`) }, places: [p], topic: 'population' };
  }
  if (p.wide) throw new Wide(p, 'population');
  // The card of the map may be late or closed: there are others to ask.
  const tag = await residents(p.name, p.at, d).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
  if (tag) return { answer: { title: say.peopleOf(p.name, num(lang, tag.n)), text: say.tagged, note: '© OpenStreetMap' }, places: [p], topic: 'population' };
  // The town may be tagged on its border and not on its point, or only the encyclopedia counts its people.
  const own = await peopleOf(p, lang, signal).catch(() => null);
  if (own) return { answer: { title: say.peopleOf(p.name, num(lang, own)), text: say.tagged, note: '© OpenStreetMap' }, places: [p], topic: 'population' };
  const { askKnow } = await import('./know');
  const said = await askKnow(`население ${p.name}`, { lang, signal });
  const n = said?.is === 'population' && haversine(said.subject.at ?? [0, 0], p.at) < 60_000 ? said.values[0]?.value : null;
  if (typeof n === 'number') return { answer: { title: say.peopleOf(p.name, num(lang, n)), text: said!.said[0] ?? '', note: [said!.source && knowDict[lang].wiki(said!.source.title), knowDict[lang].facts].filter(Boolean).join('. ') }, places: [p], topic: 'population' };
  const around = await peopleIn(p.at, 20, signal).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
  if (around === null) throw new NoData();
  return { answer: { title: say.peopleOf(p.name, num(lang, around)), text: say.inSquare, note: 'Kontur Population, CC BY 4.0' }, places: [p], topic: 'population' };
}

// ------------------------------------------------------------------- events --
const loaded = (sources: readonly EventSource[], kind: Kind) => sources.filter((s) => s.kind === kind && s.enabled && s.loaded && s.status !== 'unavailable');
/** Whose data they are and how old; `null`: nobody has them. */
async function sourceOf(kind: Kind, d: Doing): Promise<{ note: string; world: number } | null> {
  const days = kind === 'fire' ? 1 : kind === 'storm' ? 7 : 30;
  const s = await twice(() => getSummary({ bbox: null, since: Date.now() - days * DAY, kinds: [kind] }, d.signal));
  const from = loaded(s.sources, kind);
  if (!from.length) return null;
  const at = Math.max(...from.map((x) => x.observed ?? x.fetched ?? 0));
  const who = [...new Set(from.map((x) => x.attribution))].join('; ');
  const c = s.kinds[kind];
  return { note: at ? answersDict[d.lang].updated(who, dayTime(d.lang, at)) : who, world: c ? sum(c) : 0 };
}
/** Everything in an area, with its greatest ones: a page holds 500, and strong ones must not fall off it. */
export async function eventsIn(a: Area, kind: Kind, days: number, signal: AbortSignal): Promise<Happening[]> {
  const ask = { bbox: a.box, since: Date.now() - days * DAY, kinds: [kind] };
  const [some, strong] = await Promise.all([twice(() => getFeed(ask, MOST, signal)), twice(() => getFeed({ ...ask, level: 'warning' }, MOST, signal))]);
  const seen = new Set<string>();
  return [...some.events, ...strong.events].filter((e) => !seen.has(e.id) && seen.add(e.id) && a.has(e.position)).sort((x, y) => (y.value ?? 0) - (x.value ?? 0));
}
export async function countEvents(a: Area, kind: Kind, days: number, signal: AbortSignal): Promise<number> {
  const { marks } = await twice(() => getEventMarks({ bbox: a.box, since: Date.now() - days * DAY, kinds: [kind] }, ZOOM, signal));
  return marks.reduce((s, m) => s + (a.has(m.at) ? m.n : 0), 0);
}
const quakeName = (e: Happening, lang: Language) => [magnitude(e, lang), eventName(e, lang)].filter(Boolean).join(' · ');

/** Sources name places in English; the nearest town of the map has its name in every language. */
export async function whereWas(e: Happening, d: Doing): Promise<string> {
  const said = eventName(e, d.lang);
  if (d.lang === 'en' || e.names[d.lang]) return said;
  const town = await Promise.race([nearestSettlement(e.position, d.lang, datasetId(), d.signal).catch(() => null), new Promise<null>((r) => setTimeout(r, 2500, null))]);
  return town?.name && town.distance! < 1_500_000 ? nanoDict[d.lang].from(makeFormat(d.lang, t().units).distance(town.distance!), town.name) : said;
}
async function strongest(q: Extract<Question, { is: 'quake' }>, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const say = answersDict[lang];
  const p = q.where ? await placeOf(q.where, d) : null;
  const [source, area] = await Promise.all([sourceOf('earthquake', d), p ? areaOf(p, 300, 100) : { box: [-180, -85, 180, 85] as Bounds, has: () => true }]);
  if (!source) throw new NoData();
  const [list, n] = await Promise.all([eventsIn(area, 'earthquake', q.days, signal), countEvents(area, 'earthquake', q.days, signal)]);
  const within = `${say.within(q.days)}${p ? `, ${p.name}` : ''}`;
  const [e] = list;
  if (!e) return { answer: { title: say.noQuakes(within), text: say.noQuakesText, note: source.note }, places: p ? [p] : undefined, topic: 'quakes' };
  const rows = await Promise.all(list.slice(0, rowsFor(q.n, list.length)).map((x) => whereWas(x, d).then((name) => ({ name, value: magnitude(x, lang), place: asPlace(name, x.position, 'event') }))));
  return { answer: { title: say.quake(rows[0]!.value, rows[0]!.name), text: `${say.quakeText(dayTime(lang, e.at), num(lang, Math.max(n, list.length)), within)}${p ? ` ${say.about.quakes}` : ''}`, rows, note: `${source.note}. ${say.when.clock}` }, places: [rows[0]!.place], topic: 'quakes' };
}

const EVENTS: Partial<Record<Topic, { kind: Kind; days: number; coast: number }>> = { fires: { kind: 'fire', days: 1, coast: 0 }, quakes: { kind: 'earthquake', days: 30, coast: 100 }, volcanoes: { kind: 'volcano', days: 30, coast: 20 }, storms: { kind: 'storm', days: 7, coast: 300 } };
const COUNT_IN: Partial<Record<Topic, readonly string[]>> = { airports: ['ourairports-airports'], power: ['wri-power-plants'], heritage: ['unesco-world-heritage'], cameras: ['public-cameras', 'osm-webcams'], glaciers: ['rgi-glaciers-world'] };
/** Closed airfields and helipads stand in the table, but they are not airports. */
const UNCOUNTED: Partial<Record<Topic, readonly string[]>> = { airports: ['closed', 'heliport', 'other'] };
/** One kind of power plants, when it is named. */
const ONLY: readonly (readonly [Topic, string, RegExp])[] = [
  ['power', 'nuclear', /аэс|атомн|атом электр|nuclear/], ['power', 'hydro', /гэс|гидро|су электр|hydro/], ['power', 'solar', /солнечн|күн электр|solar/], ['power', 'wind', /ветр|ветер|жел электр|wind/], ['power', 'coal', /угольн|көмір|coal/],
];
async function count(q: Extract<Question, { is: 'count' }>, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const say = answersDict[lang];
  const p = q.where ? await placeOf(q.where, d) : null;
  const title = (n: number) => `${say.count[q.topic]!(num(lang, n))}${p ? ` · ${p.name}` : ''}`;
  const end = { places: p ? [p] : undefined, topic: q.topic };
  if (q.topic === 'satellites') {
    // They are on their way to the map; the same ones are counted.
    for (let i = 0; i < 40 && !sky.get().satellites; i++) await new Promise((r) => setTimeout(r, 250));
    const n = sky.get().satellites?.all.length;
    if (!n || signal.aborted) throw new NoData();
    return { answer: { title: `${say.count.satellites!(num(lang, n))}`, text: say.about.satellites }, topic: 'satellites' };
  }
  const event = EVENTS[q.topic];
  const area = p && (await areaOf(p, 100, event?.coast));
  if (event) {
    const source = await sourceOf(event.kind, d);
    if (!source) throw new NoData();
    const n = area ? await countEvents(area, event.kind, event.days, signal) : source.world;
    const list = n && q.topic !== 'fires' ? await eventsIn(area ?? { box: [-180, -85, 180, 85], has: () => true }, event.kind, event.days, signal) : [];
    const rows = await Promise.all(
      list.slice(0, 5).map((e) => (q.topic === 'quakes' ? whereWas(e, d) : Promise.resolve(eventName(e, lang))).then((name) => ({ name: name || say.count[q.topic]!(''), value: magnitude(e, lang) || dayTime(lang, e.at), place: asPlace(name, e.position, q.topic === 'volcanoes' ? 'volcano' : 'event') }))),
    );
    const about = q.topic === 'fires' ? say.about.fires : q.topic === 'quakes' ? (p ? say.about.quakes : '') : q.topic === 'volcanoes' ? say.about.volcanoes : '';
    return { answer: { title: title(n), text: [about, p?.land && say.borders].filter(Boolean).join(' '), rows, note: source.note }, ...end };
  }
  const layers = (COUNT_IN[q.topic] ?? []).flatMap((id) => catalogStore.get().catalog?.layers.find((l) => l.id === id && !l.closed && l.status !== 'empty') ?? []);
  if (!layers.length) throw new NoData();
  const ids = layers.map((l) => l.id);
  const by = new Map<string, number>();
  // A window with too much in it is asked for in coarser groups.
  for (const zoom of area ? [ZOOM, 7, 5] : [2]) {
    const marks = Object.values(await twice(() => getMarks({ dataset: datasetId(), layers: ids, bbox: area?.box ?? [-180, -85, 180, 85], zoom, among: ids.length, beside: [], q: '', lang }, signal)));
    if (marks.some((l) => l.truncated) && zoom > 5) continue;
    for (const m of marks.flatMap((l) => l.marks)) {
      if (area && !area.has(m.at)) continue;
      const kinds = m.by && Object.keys(m.by).length ? m.by : { [m.category ?? '']: m.n };
      for (const [k, x] of Object.entries(kinds)) by.set(k, (by.get(k) ?? 0) + x);
    }
    break;
  }
  const only = ONLY.find(([topic, , said]) => topic === q.topic && said.test(d.text.toLowerCase()))?.[1];
  const names = new Map(layers.flatMap((l) => l.categories.map((c) => [c.id, nameOf(c.names, lang, c.id)] as const)));
  const n = [...by].reduce((s, [k, x]) => s + (only ? (k === only ? x : 0) : UNCOUNTED[q.topic]?.includes(k) ? 0 : x), 0);
  const rows = [...by].filter(([k]) => names.has(k)).sort((a, b) => b[1] - a[1]).map(([k, x]) => ({ name: names.get(k)!, value: num(lang, x) }));
  return { answer: { title: only ? `${names.get(only)}: ${num(lang, n)}${p ? ` · ${p.name}` : ''}` : title(n), text: [say.about.rest, p?.land && say.borders].filter(Boolean).join(' '), rows, note: [...new Set(layers.map((l) => l.source?.attribution).filter(Boolean))].join('; ') }, ...end };
}

// ------------------------------------------------------- heights, distances --
const metres = (l: Language, m: number) => amount(l, m, 'm');
async function higher(q: Extract<Question, { is: 'higher' }>, d: Doing): Promise<Said> {
  const { lang } = d;
  const say = answersDict[lang];
  const places = await Promise.all(q.names.map((n) => placeOf(n, d)));
  const list = (await Promise.all(places.map(async (p) => ({ p, h: await heightOf(p, d) })))).sort((a, b) => b.h - a.h);
  const [a, b] = list as [(typeof list)[0], (typeof list)[0]];
  const by = Math.round(a.h) - Math.round(b.h);
  return {
    answer: { title: by ? say.higher(a.p.name, metres(lang, by), b.p.name) : say.equal, text: `${say.summit(a.p.name, metres(lang, a.h))}, ${say.summit(b.p.name, metres(lang, b.h))}.`, rows: list.map(({ p, h }) => ({ name: p.name, value: metres(lang, h), place: p })), note: list.every((x) => x.p.height) ? say.heights : say.relief },
    places: list.map((x) => x.p),
  };
}
async function summits(where: string | null, d: Doing): Promise<Said> {
  const { lang } = d;
  const say = answersDict[lang];
  const of = where ? (continentIn(where) ?? (await countryOf(where, lang))?.land?.code) : 'world';
  const some = SUMMITS.filter((s) => of && s.of.includes(of));
  if (!some.length) throw new NoData();
  const list = (await Promise.all(some.map((s) => summitPlace(s, d)))).filter((p) => p.height).sort((a, b) => b.height! - a.height!);
  // Without one of them another would be called the highest.
  if (list.length < some.length) throw new NoData();
  const rows = list.map((p) => ({ name: p.name, value: metres(lang, p.height!), place: p }));
  return { answer: { title: say.summit(rows[0]!.name, rows[0]!.value), text: say.summits, rows, note: say.heights }, places: list.slice(0, 3) };
}
async function height(where: string, d: Doing): Promise<Said> {
  const say = answersDict[d.lang];
  const p = await placeOf(where, d);
  if (p.class === 'country') return { answer: say.cannot };
  if (p.wide) throw new Wide(p, null);
  const h = await heightOf(p, d);
  return { answer: { title: say.height(p.name, metres(d.lang, h)), text: p.height ? '' : say.heightText, note: p.height ? say.heights : say.relief }, places: [p] };
}

const ROAD = 3_000_000;
async function far(names: string[], d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const say = answersDict[lang];
  const [a, b] = names.length > 1 ? await Promise.all(names.map((n) => placeOf(n, d))) : [await hereOf(d), await placeOf(names[0]!, d)];
  const f = makeFormat(lang, t().units);
  const line = distance(a!.at, b!.at);
  const answer: Answer = { title: say.far(a!.name, b!.name, f.distance(line)), text: say.farText, rows: [{ name: say.straight, value: f.distance(line) }] };
  // Across half of the Earth a way by road takes too long to look for; then nothing is said of it.
  const later =
    line > ROAD
      ? undefined
      : getRoute({ profile: 'car', points: [a!.at, b!.at], alternatives: 0, lang, avoid: [] }, datasetId(), signal).then(
          ({ routes: [r] }) => r && { ...answer, rows: [...answer.rows!, { name: say.roads, value: f.distance(r.distance) }, { name: say.drive, value: f.duration(r.duration) }], note: '© OpenStreetMap' },
          () => undefined,
        );
  return { answer, later, places: [a!, b!] };
}

// ------------------------------------------------------- dangers and advice --
const KIND: Record<Exclude<(typeof DANGERS)[number], 'weather'>, { kind: Kind; km: number; days: number; coast: number }> = {
  quakes: { kind: 'earthquake', km: 300, days: 30, coast: 100 }, fires: { kind: 'fire', km: 50, days: 1, coast: 0 }, volcanoes: { kind: 'volcano', km: 300, days: 30, coast: 20 }, storms: { kind: 'storm', km: 1000, days: 7, coast: 300 }, air: { kind: 'air', km: 25, days: 1, coast: 0 },
};
async function risk(where: string | null, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const { risk: say, ...words } = answersDict[lang];
  const p = await placeOr(where, d);
  const kinds = Object.keys(KIND) as (keyof typeof KIND)[];
  const summary = await twice(() => getSummary({ bbox: null, since: Date.now() - DAY, kinds: kinds.map((k) => KIND[k].kind) }, signal));
  const about = async (of: keyof typeof KIND): Promise<Known[typeof of]> => {
    const k = KIND[of];
    if (!loaded(summary.sources, k.kind).length) return null;
    const as = (e: Happening, km: number): Event => ({ at: e.position, value: e.value, level: e.level, km, name: quakeName(e, lang) });
    if (!p.land && !p.wide) {
      const near = await twice(() => eventsNear(p.at, k.km, k.kind, k.days, signal));
      return near && { n: near.list.length, events: near.list.map((e) => as(e, haversine(p.at, e.position) / 1000)) };
    }
    const area = await areaOf(p, k.km, k.coast);
    const [list, n] = await Promise.all([eventsIn(area, k.kind, k.days, signal), countEvents(area, k.kind, k.days, signal)]);
    // Somewhere in a large country there is always a fire or a volcano: that is not yet a danger for the whole of it.
    const km = (e: Happening) => (of === 'volcanoes' ? 101 : of === 'fires' && e.level !== 'critical' ? 21 : 0);
    return { n: Math.max(n, list.length), events: list.map((e) => as(e, km(e))) };
  };
  const found = await Promise.all(kinds.map((k) => about(k).catch((e) => (isAbort(e) ? Promise.reject(e) : null))));
  const f = p.land || p.wide ? null : await forecastAt(p.at, signal);
  const known = { ...Object.fromEntries(kinds.map((k, i) => [k, found[i]])), weather: f && outlook(ahead(hoursOf(f), Date.now(), 72)) } as Known;
  const { findings, unknown } = judge(known);
  if (!findings.length) throw new NoData();
  const worst = findings.filter((x) => x.rank === findings[0]!.rank && x.rank !== 'calm');
  const names = worst.map((x) => say.names[x.of]).join(', ');
  const rank = findings[0]!.rank;
  const missing = unknown.filter((x) => !((p.land || p.wide) && x === 'weather'));
  const w = known.weather;
  const rows = findings.map((x) => {
    const place = x.worst && x.n ? asPlace(x.worst.name || say.names[x.of], x.worst.at, x.of === 'volcanoes' ? 'volcano' : 'event') : undefined;
    const label = x.of === 'weather' ? say.rows.weather : `${say.rows[x.of]}${p.land ? '' : `, ${say.up(amount(lang, KIND[x.of].km, 'km'))}`}`;
    if (x.of === 'weather') return { name: label, value: w ? `${words.weather.from(degrees(lang, w.min), degrees(lang, w.max))}, ${words.weather.gusts} ${amount(lang, w.gusts, 'm/s')}` : '' };
    const more = !x.n || !x.worst ? '' : x.of === 'quakes' ? ` · M${NB}${num(lang, x.worst.value ?? 0, 1, 1)}` : p.land ? '' : ` · ${amount(lang, x.worst.km, 'km')}`;
    return { name: label, value: x.n ? `${!p.land && x.n >= MOST ? '≥' : ''}${num(lang, x.n)}${more}` : say.no, place };
  });
  const times = summary.sources.filter((s) => s.loaded).map((s) => s.fetched ?? 0);
  return {
    answer: {
      title: `${p.name}. ${rank === 'danger' ? say.danger(names) : rank === 'watch' ? say.watch(names) : p.land ? say.noneLand : say.none}`,
      text: [...worst.slice(0, 2).map((x) => say.why[x.of]), missing.length && say.unknown(missing.map((x) => say.names[x]).join(', ')), p.land && say.askCity, say.limits].filter(Boolean).join(' '),
      rows,
      note: words.updated([...new Set(kinds.flatMap((k) => (known[k] ? loaded(summary.sources, KIND[k].kind).map((s) => SHORT[s.id] ?? s.attribution) : [])).concat(w ? ['ECMWF'] : []))].join(', '), dayTime(lang, Math.max(...times))),
    },
    places: [p],
    topic: worst[0] && worst[0].of !== 'weather' ? worst[0].of : null,
  };
}
/** Whole attributions of five sources would not leave room for the answer; they stand under the map. */
export const SHORT: Record<string, string> = { 'usgs-earthquakes': 'USGS', 'firms-viirs-world': 'NASA FIRMS', 'firms-viirs-area': 'NASA FIRMS', 'erupting-volcanoes': 'VAAC', 'tropical-cyclones': 'NOAA NHC', 'sensor-community-air': 'Sensor.Community' };

async function packing(where: string | null, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const { pack: say, weather: w, ...words } = answersDict[lang];
  const p = await placeOr(where, d);
  // One forecast does not fit a whole country.
  if (p.class === 'country' || p.wide) return { answer: { title: words.cannot.title, text: words.risk.askCity }, places: [p] };
  const [f, h] = await Promise.all([forecastAt(p.at, signal), heightOf(p, d).catch((e) => (isAbort(e) ? Promise.reject(e) : null))]);
  const now = Date.now();
  const o = f && outlook(ahead(hoursOf(f), now, 72));
  if (!o) throw new NoData();
  const things = pack(o, h);
  return {
    answer: {
      title: things.length ? `${say.title(p.name)} — ${things.slice(0, 2).map((x) => say.things[x][0].toLowerCase()).join(', ')}` : say.title(p.name),
      text: `${say.text(w.from(degrees(lang, o.min), degrees(lang, o.max)), o.rain >= FALLS ? `${w.rain} ${amount(lang, o.rain, 'mm', 1)}` : w.none)} ${say.limits}`,
      rows: things.map((x) => ({ name: say.things[x][0], value: say.things[x][1] })),
      note: words.forecast(`${dayTime(lang, now)} – ${dayTime(lang, now + 3 * DAY)}`),
    },
    places: [p],
    topic: 'temperature',
  };
}
async function going(q: Extract<Question, { is: 'when' }>, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const { when: say, weather: w, ...words } = answersDict[lang];
  const said = await placeOr(q.where, d);
  // In a country, its first city.
  const city = said.land && citiesOf(said.land.code)[0];
  const p = city ? asPlace(city.names[lang], city.at) : said;
  if (p.wide) return { answer: { title: words.cannot.title, text: words.risk.askCity }, places: [p] };
  const f = await forecastAt(p.at, signal);
  if (!f) throw new NoData();
  const o = outing(hoursOf(f), p.at[0], Date.now(), q.day);
  const day = words.days[q.day]!;
  if (!o) return { answer: { title: say.late, text: say.lateText }, places: [p] };
  const line = (h: Hour) => `${degrees(lang, h.temperature!)}, ${w.wind.toLowerCase()} ${amount(lang, h.wind ?? 0, 'm/s')}, ${(h.rain ?? 0) >= FALLS ? `${w.rain} ${amount(lang, h.rain!, 'mm', 1)}` : w.none}`;
  const clock = new Intl.DateTimeFormat('ru', { hour: '2-digit', minute: '2-digit' }).format(o.best.at);
  return {
    answer: {
      title: `${o.bad ? say.bad(day) : o.same && o.hours.length > 1 ? say.same(day) : say.title(day, clock)} · ${p.name}`,
      text: o.bad ? `${line(o.best)}.` : `${line(o.best)}. ${o.same ? '' : say.text}`.trim(),
      rows: o.hours.map((h) => ({ name: `${dayTime(lang, h.at)}${h === o.best && !o.same && !o.bad ? ` — ${say.best}` : ''}`, value: line(h) })),
      note: `${words.forecast(dayTime(lang, o.best.at))}. ${say.clock}`,
    },
    places: [p],
    topic: 'temperature',
  };
}

async function about(where: string, d: Doing): Promise<Said> {
  const { lang, signal } = d;
  const say = answersDict[lang].place;
  const p = await placeOf(where, d);
  if (p.wide && !isLake(p)) throw new Wide(p, null);
  const told = await (await import('./tell')).aboutPlace(p, d);
  if (told) return { answer: told, places: [p] };
  const facts: Fact[] = await factsOf(p, lang, signal);
  const tag = p.land || p.wide || isSummit(p) || facts.some((f) => f.id === 'population') ? null : await residents(p.name, p.at, d).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
  if (!facts.length && !tag) throw new NoData();
  return { answer: { title: p.name, text: say.text(className(p.class, lang).toLowerCase()), rows: [...(tag ? [{ name: `${nanoDict[lang].facts.population} (OpenStreetMap)`, value: num(lang, tag.n) }] : []), ...facts.map((f) => ({ name: f.label, value: minus(factText(f, lang)) }))], note: say.sources }, places: [p] };
}

const SHOWN: Partial<Record<Extract<Question, { is: 'why' }>['id'] & string, Topic>> = { volcano: 'volcanoes', quake: 'quakes', storm: 'storms', glacier: 'glaciers', snow: 'snow', wind: 'wind', rain: 'rain', satellite: 'satellites', night: 'night', flood: 'floods' };

// -------------------------------------------------------------------- acting --
async function say(q: Question, d: Doing): Promise<Said> {
  const words = answersDict[d.lang];
  switch (q.is) {
    case 'help':
      return { answer: { ...words.help, rows: words.help.rows.map(([name, value]) => ({ name, value, ask: value })) } };
    case 'hello': case 'thanks': case 'danger': case 'person':
      return { answer: words[q.is] };
    case 'cities': return rankCities(q, d);
    case 'lands': return rankLands(q, d);
    case 'quake': return strongest(q, d);
    case 'higher': return higher(q, d);
    case 'summits': return summits(q.where, d);
    case 'count': return count(q, d);
    case 'weather': return weather(q, d);
    case 'people': return people(q.where, d);
    case 'height': return height(q.where, d);
    case 'about': return about(q.where, d);
    case 'far': return far(q.names, d);
    case 'risk': return risk(q.where, d);
    case 'pack': return packing(q.where, d);
    case 'when': return going(q, d);
    case 'why': {
      if (!q.id) {
        const told = await (await import('./know')).answerLast(d);
        return { answer: told.answer, places: told.places.slice(0, 1) };
      }
      const [title, text] = q.id in words.explain ? words.explain[q.id as Explained] : mindDict[d.lang].explain[q.id as Told];
      return { answer: { title, text, note: words.short }, topic: SHOWN[q.id] ?? null };
    }
  }
}

/** The planet with a topic behind an answer. That there is no layer for it is not a failure of the answer. */
async function behind(topic: Topic, d: Doing) {
  await d.run({ do: 'show', places: [], topic });
  if (!d.signal.aborted && nano.get().problem) nano.set({ problem: null, phase: 'done', there: true });
}

async function act(q: Question, d: Doing) {
  const words = answersDict[d.lang];
  if (q.is === 'count' && q.topic === 'satellites') {
    // Counted as they appear on the map.
    const shown = behind('satellites', d);
    shown.catch(() => {});
    const said = await say(q, d).catch((e) => (isAbort(e) ? Promise.reject(e) : { answer: words.noData }));
    d.answer(said.answer);
    return shown;
  }
  let said: Said;
  try {
    said = await say(q, d);
  } catch (e) {
    if (isAbort(e) || d.signal.aborted) throw e;
    // The plan says it in the same words as for a flight.
    if (e instanceof Missing) return d.run({ do: 'fly', places: [e.message], topic: null });
    if (e instanceof Wide) return d.run({ do: e.topic ? 'show' : 'fly', places: [e.place.name], topic: e.topic }, [e.place]);
    if (!(e instanceof NoData)) console.error(e);
    said = { answer: words.noData };
  }
  // An answer without a source has found nothing: there is nothing to explain.
  const way = q.is in howDict[d.lang] ? howDict[d.lang][q.is as WayOf] : null;
  const explained = (a: Answer): Answer => (way && a.note && !a.how ? { ...a, how: { sources: [{ name: a.note }], ...way } } : a);
  d.answer(explained(said.answer));
  void said.later?.then((a) => a && d.answer(explained(a)));
  if (said.places?.length) await d.tour(said.places, said.topic ?? null);
  else if (said.topic) await behind(said.topic, d);
}

/** Questions about the data: the coldest city, is it dangerous there, what to take along. */
/** An answer to a question that Jafari Nano has recognized. */
export const answerTo = (q: Question, d: Doing) => act(q, d);
export const readQuestion: Reader = (text) => {
  const q = readQuestionText(text);
  return q && ((d) => act(q, d));
};

/** The language of the question, not of the page. */
