import type { Bounds, Language, LngLat } from '@jafari/maps';
import { nanoDict, type NanoDict } from '../../i18n/nano';
import { mindDict } from '../../i18n/nano-mind';
import { num } from '../../i18n/plural';
import { nearDict } from '../../i18n/nano-near';
import { unitName } from '../../i18n/units';
import { ApiError, type FeatureCard, getElevations, getFeature, type Hit, search } from '../../lib/api';
import { getAround } from '../../lib/around';
import { getForecast, getMarks, getThing, type PointForecast } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { haversine } from '../../lib/geo';
import { frameOfShape, getBorders, getStatistics, newest, type Statistics, type Territory } from '../../lib/statistics';
import { getHexes } from '../analytics/api';
import { getFeed, getSummary, type Happening, type Kind } from '../command/model';
import { catalogStore } from '../layers/store';
import { modelsOf } from '../weather/store';
import { type Kind as Part, namedAs, NAMED } from './names';
import { forms, type Topic } from './plan';

/** A number with its words. It runs up on the screen, so it stays a number. */
export interface Fact {
  id: string;
  label: string;
  value: number;
  digits: number;
  unit: string;
  /** Before the number: M for a magnitude, ≥ when not all were counted. */
  sign?: string;
  /** Under the number: where the strongest one was. */
  note?: string;
}
export const factText = (f: Fact, lang: Language, value = f.value) => `${f.sign ?? ''}${num(lang, value, f.digits)}${f.unit && `\u00A0${f.unit}`}`;

export interface Place {
  name: string;
  at: LngLat;
  class: string;
  bounds: Bounds | null;
  /** A country with its numbers. */
  land: Territory | null;
  /** On the map, when it was found there. */
  id?: string;
  /** Of a summit, as it was surveyed, m: a model of the relief smooths it away. */
  height?: number | null;
  /** A row of the file of the user with its own numbers: such a place is never shown to a model. */
  facts?: Fact[];
  /** What stands over the name instead of the class. */
  sub?: string;
  /** A sea, a range or a continent: the numbers of its middle say nothing of the whole. */
  wide?: boolean;
  /** How near it is looked at, when its size says so and not its class. */
  zoom?: number;
}
export const isSummit = (p: { class: string }) => p.class === 'peak' || p.class === 'volcano';
/** What people mean by a name rather than a shop that is called so. */
const NOTABLE = new Set(['country', 'region', 'city', 'town', 'village', 'peak', 'volcano', 'river', 'lake', 'reservoir', 'glacier', 'mountain_pass', 'airport']);
export const likeliest = (hits: readonly Hit[]): Hit | undefined => {
  const first = hits[0];
  if (!first || NOTABLE.has(first.class)) return first;
  return hits.find((h) => NOTABLE.has(h.class) && h.score > first.score - 0.05) ?? first;
};

/** "Бразилия" is the country, although the index holds its capital "Бразилиа" for as good: who is called just so goes before who is called almost so. */
export function calledSo(names: readonly string[], land: boolean, hits: readonly Hit[]): Hit | undefined {
  const same = (h: Hit) => names.some((n) => plain(n) === plain(h.name));
  const best = hits[0]?.score ?? 0;
  if (land) return hits.find((h) => h.class === 'country' && h.score > best - 0.1);
  return hits[0] && !same(hits[0]) ? hits.find((h) => NOTABLE.has(h.class) && h.score > best - 0.05 && same(h)) : undefined;
}
const plain = (s: string) => s.toLowerCase().replace(/ё/g, 'е');

const DAY = 86_400_000;
export const WORLD_STATISTICS = 'world-statistics';

/** A square around a place, `km` from side to side. */
export function squareAround([lon, lat]: LngLat, km: number): Bounds {
  const dy = km / 2 / 111.32;
  const dx = Math.min(179, dy / Math.max(0.05, Math.cos((lat * Math.PI) / 180)));
  return [lon - dx, Math.max(-85, lat - dy), lon + dx, Math.min(85, lat + dy)];
}

let lands: Promise<Statistics | null> | null = null;
/** Numbers of countries come once; a failure is tried again the next time. */
export function countries(): Promise<Statistics | null> {
  const dataset = datasets.get().current?.id;
  if (!dataset || !catalogStore.get().catalog?.layers.some((l) => l.id === WORLD_STATISTICS)) return Promise.resolve(null);
  lands ??= getStatistics(WORLD_STATISTICS, dataset).catch(() => ((lands = null), null));
  return lands;
}

/** Nothing alike is worse than nothing: "Everest" must not lead to Everett. */
const LEAST = 0.78;
/** So well known that no other case of the word is looked for. */
const CERTAIN = 0.9;
const SMALL = new Set(['town', 'village', 'hamlet']);
const alike = (a: string, b: string) => a.toLowerCase().replace(/ё/g, 'е') === b.toLowerCase().replace(/ё/g, 'е');
/** Of what was found for each form of a word, the word itself first: "Астаны" is Астана and neither a village Astaani nor a street. */
export function bestForm(words: readonly string[], lists: readonly (readonly Hit[])[]): Hit[] {
  const notable = lists.map((l, i) => (i ? l.filter((h) => NOTABLE.has(h.class)) : l));
  const score = (l: readonly Hit[]) => l.find((h) => NOTABLE.has(h.class))?.score ?? (l.length ? LEAST : 0);
  /** 2: just so is called a city or a country, 1: something small, 0: nothing is. */
  const called = (l: readonly Hit[], word: string) => Math.max(0, ...l.filter((h) => NOTABLE.has(h.class) && alike(h.name, word)).map((h) => (SMALL.has(h.class) ? 1 : 2)));
  let best = 0;
  for (let i = 1; i < notable.length; i++) {
    const [now, next] = [called(notable[best]!, words[best]!), called(notable[i]!, words[i]!)];
    if (next > now || (next === now && score(notable[i]!) > score(notable[best]!) + 0.03)) best = i;
  }
  const list = notable[best]!;
  const own = list.filter((h) => NOTABLE.has(h.class) && alike(h.name, words[best]!));
  return own.length && best ? [...own, ...list.filter((h) => !own.includes(h))] : [...list];
}
/** Cities and parts of the world that need no search; the index takes the Alps for a village. */
export function known(name: string, lang: Language): Place | null {
  const n = namedAs(name);
  if (!n?.at) return null;
  const called = n.names[lang][0]!;
  // A place of the user is a point on the ground and not a city.
  if (n.own) return { name: called, at: n.at, class: 'place', bounds: null, land: null };
  if (!n.bounds) return { name: called, at: n.at, class: 'city', bounds: null, land: null };
  const [w, s, e, north] = n.bounds;
  const kind = mindDict[lang].kinds[n.is as Part];
  return { name: called, at: n.at, class: 'region', bounds: [w, s, e < w ? e + 360 : e, north], land: null, wide: true, sub: kind[0]!.toUpperCase() + kind.slice(1) };
}
export async function find(name: string, lang: Language, topic: Topic | null, signal: AbortSignal): Promise<Place | null> {
  const own = known(name, lang);
  if (own) return own;
  // The Andes, the Gulf of Guinea, Bavaria: the index has none of them.
  if (!namedAs(name)) {
    const part = (await import('./regions')).regionAt(name, lang);
    if (part) return part;
  }
  const dataset = datasets.get().current;
  if (!dataset) return null;
  // The search finishes a word that is being typed: "Дом" would be Доминика. A short name here is a whole one.
  const begun = (q: string, h: Hit) => q.length < 5 && h.name.length > q.length + 2 && h.name.toLowerCase().startsWith(q.toLowerCase()) && /^\p{L}/u.test(h.name.slice(q.length));
  const ask = async (q: string) => (await search({ q, lang, limit: 6, dataset: dataset.id }, signal)).filter((h) => h.score >= LEAST && !begun(q, h));
  const [as, ...others] = forms(name);
  let hits = await ask(as!);
  // "В Астане" is of the capital, although a small town far away is called just so.
  if (others.length && !(hits[0] && hits[0].score >= CERTAIN)) {
    const lists = await Promise.all(others.map((q) => ask(q).catch(() => [])));
    hits = bestForm([as!, ...others], [hits, ...lists]);
  }
  const hit = (topic === 'volcanoes' && hits.find(isSummit)) || calledSo([name, ...forms(name)], namedAs(name)?.is === 'land', hits) || likeliest(hits);
  if (!hit) return null;
  const place: Place = { name: hit.name || name, at: hit.position, class: hit.class, bounds: hit.bbox, land: null, id: hit.id };
  if (isSummit(hit)) {
    const card = await getFeature(dataset.id, hit.id, lang, hit.position, signal).catch(() => null);
    const ele = Number.parseFloat(card?.attrs.ele ?? '');
    return { ...place, height: Number.isFinite(ele) ? ele : null };
  }
  if (hit.class !== 'country') return place;
  const s = await countries();
  const land = s?.units.find((u) => u.level === 'country' && Object.values(u.names).includes(hit.name)) ?? null;
  if (!land) return place;
  const borders = await getBorders(WORLD_STATISTICS, dataset.id, signal).catch(() => ({}) as Awaited<ReturnType<typeof getBorders>>);
  return { ...place, land, bounds: frameOfShape(borders[land.code]) ?? hit.bbox };
}

/** The nearest hours of the first model there is. */
export async function forecastAt(at: LngLat, signal: AbortSignal): Promise<PointForecast | null> {
  const source = modelsOf(catalogStore.get().catalog?.layers ?? []).keys().next().value;
  return source ? getForecast(source, at, signal).catch(() => null) : null;
}

/** `null`: it is not known, which is not zero. */
export async function peopleIn(at: LngLat, km: number, signal: AbortSignal): Promise<number | null> {
  const dataset = datasets.get().current;
  if (!dataset) return null;
  const a = await twice(() => getHexes({ dataset: dataset.id, bbox: squareAround(at, km), resolution: km > 10 ? 6 : 8, measure: 'population', layers: {}, words: {} }, signal)).catch(() => null);
  return a && a.sources.length && !a.partial ? a.total : null;
}

export interface Around {
  list: Happening[];
  /** There are more of them than were asked for. */
  more: boolean;
}
export async function eventsNear(at: LngLat, km: number, kind: Kind, days: number, signal: AbortSignal): Promise<Around | null> {
  const feed = await getFeed({ bbox: squareAround(at, km * 2), since: Date.now() - days * DAY, kinds: [kind] }, 500, signal).catch(() => null);
  if (!feed) return null;
  return { list: feed.events.filter((e) => haversine(at, e.position) <= km * 1000).sort((a, b) => (b.value ?? 0) - (a.value ?? 0)), more: feed.next !== null };
}

const EVENT_OF: Partial<Record<Topic, { kind: Kind & keyof NanoDict['events']; days: number }>> = {
  quakes: { kind: 'earthquake', days: 30 },
  fires: { kind: 'fire', days: 1 },
  volcanoes: { kind: 'volcano', days: 30 },
  storms: { kind: 'storm', days: 7 },
};
export const eventName = (e: Happening, lang: Language) => e.names[lang] || e.names.en || e.names.ru || '';
export const magnitude = (e: Happening, lang: Language) => (e.kind === 'earthquake' && e.value !== null ? `M\u00A0${num(lang, e.value, 1, 1)}` : '');

/** What happens in an area, and its greatest events in the order of their strength. */
export async function happenings(topic: Topic, bounds: Bounds | null, lang: Language, signal: AbortSignal): Promise<{ facts: Fact[]; top: Happening[] }> {
  const of = EVENT_OF[topic];
  if (!of) return { facts: [], top: [] };
  const d = nanoDict[lang];
  const ask = { bbox: bounds, since: Date.now() - of.days * DAY, kinds: [of.kind] };
  const [sum, high, mid] = await Promise.all([
    getSummary(ask, signal).catch(() => null),
    getFeed({ ...ask, level: 'critical' }, 100, signal).catch(() => null),
    getFeed({ ...ask, level: 'warning' }, 200, signal).catch(() => null),
  ]);
  const c = sum?.kinds[of.kind];
  const seen = new Set<string>();
  const top = [...(high?.events ?? []), ...(mid?.events ?? [])]
    .filter((e) => !seen.has(e.id) && seen.add(e.id))
    .sort((a, b) => (of.kind === 'volcano' || of.kind === 'storm' ? 0 : (b.value ?? 0) - (a.value ?? 0)));
  const facts: Fact[] = c ? [{ id: of.kind, label: d.events[of.kind], value: c.info + c.warning + c.critical, digits: 0, unit: '' }] : [];
  const first = top[0];
  if (of.kind === 'earthquake' && first?.value != null) facts.push({ id: 'strongest', label: d.events.strongest, value: first.value, digits: 1, unit: '', sign: 'M\u00A0', note: eventName(first, lang) });
  return { facts, top };
}

const LAND_FACTS = ['population', 'gdp_per_person', 'life_expectancy', 'density'] as const;
async function landFacts(land: Territory, lang: Language): Promise<Fact[]> {
  const s = await countries();
  return LAND_FACTS.flatMap((id): Fact[] => {
    const i = s?.indicators.find((x) => x.id === id);
    const v = i && newest(land, i);
    return v ? [{ id, label: `${nanoDict[lang].facts[id]}, ${v.year}`, value: v.value, digits: i.decimals, unit: unitName(i.unit, lang) }] : [];
  });
}

const WATER = new Set(['lake', 'reservoir']);
const TOWNS = new Set(['city', 'town', 'village', 'hamlet', 'suburb']);
/** A lake is as wide as a region, but it has numbers of its own. */
export const isLake = (p: Place) => WATER.has(p.class) || (!!p.wide && NAMED.some((n) => n.is === 'lake' && n.at && n.at[0] === p.at[0] && n.at[1] === p.at[1]));
/** What stands on the map under this name just there. */
/** The server of the whole world is sometimes busy for a moment; a country it has only begun to read is then not found either. */
export async function twice<T>(ask: () => Promise<T>, busy: readonly number[] = [429, 503]): Promise<T> {
  for (const pause of [700, 2000, 4000]) {
    try {
      return await ask();
    } catch (e) {
      if (!(e instanceof ApiError) || !busy.includes(e.status)) throw e;
      await new Promise((r) => setTimeout(r, pause));
    }
  }
  return ask();
}
/** A lake is its shores and not a point of the same name; of towns the best match, for a part of London has an outline and London has none. */
async function onMap(p: Place, classes: ReadonlySet<string>, lang: Language, signal: AbortSignal): Promise<FeatureCard | null> {
  const dataset = datasets.get().current?.id;
  if (!dataset) return null;
  if (p.id && classes.has(p.class)) return twice(() => getFeature(dataset, p.id!, lang, p.at, signal));
  const near = p.bounds ?? squareAround(p.at, 120);
  const bare = p.name.replace(/^(?:озеро|lake)\s+|\s+(?:көлі|lake)$/gi, '');
  const lists = await Promise.all([...new Set([p.name, bare])].map((q) => twice(() => search({ q, lang, limit: 8, dataset, bbox: near }, signal))));
  const hit = lists.flat().filter((h) => /^[nwr]\d/.test(h.id) && classes.has(h.class) && h.score > LEAST).sort((a, b) => (classes === TOWNS ? 0 : Number(!!b.bbox) - Number(!!a.bbox)) || b.score - a.score)[0];
  return hit ? twice(() => getFeature(dataset, hit.id, lang, hit.position, signal)) : null;
}
/** "Alaköl", "Lake Alakol" and "Alakol" are one name. */
export const bareLake = (n: string) => n.normalize('NFD').replace(/[\u0300-\u036f']/g, '').toLowerCase().replace(/^(?:lake|lago|lac) | lake$/g, '').trim();
const GLOBATHY = 'globathy-lakes-world';
/** The numbers of the table go from the largest lake to the smallest. Measured depths of the table are whole metres; the rest is worked out from the shores and may be ten times too much. */
async function depthOf(card: FeatureCard, lang: Language, signal: AbortSignal): Promise<number | null> {
  const dataset = datasets.get().current?.id;
  const box = card.bbox;
  if (!dataset || !box || !catalogStore.get().catalog?.layers.some((l) => l.id === GLOBATHY)) return null;
  const all = await getMarks({ dataset, layers: [GLOBATHY], bbox: [box[0] - 0.05, box[1] - 0.05, box[2] + 0.05, box[3] + 0.05], zoom: 14, among: 1, beside: [], q: '', lang }, signal).catch(() => null);
  const marks = Object.values(all ?? {}).flatMap((l) => l.marks).filter((m) => m.id && m.n === 1).sort((a, b) => Number(a.id) - Number(b.id)).slice(0, 12);
  const names = new Set([card.name ?? '', ...Object.values(card.names)].map(bareLake));
  for (const m of marks) {
    const c = await getThing({ source: GLOBATHY, id: m.id! }, lang, signal).catch(() => null);
    const depth = c?.props.find((x) => x.id === 'depth')?.value;
    // Two lakes may lie in one window: only the one that is called so.
    if (typeof depth === 'number' && Number.isInteger(depth) && names.has(bareLake(c!.names.en ?? '-'))) return depth;
  }
  return null;
}
/** Farther than this from the others a piece is of another river of this name, km: a reservoir fits in. */
const BREAK = 60;
/** All the pieces of a river that lie one after another, metres. */
async function lengthOf(card: FeatureCard, dataset: string, lang: Language, signal: AbortSignal): Promise<number | null> {
  const [x, y] = card.position;
  const bbox: Bounds = [Math.max(-180, x - 15), Math.max(-85, y - 9), Math.min(180, x + 15), Math.min(85, y + 9)];
  const all = await getAround({ dataset, lang, layers: [{ id: 'water', categories: ['river'] }], where: { bbox }, q: card.name!, exact: true, order: 'size', limit: 100 }, signal, 3);
  const up = BREAK / 111.32;
  const wide = up / Math.max(0.1, Math.cos((y * Math.PI) / 180));
  let ours: Bounds[] = [card.bbox ?? [x, y, x, y]];
  let left = all.hits.filter((h) => h.bbox && h.size?.length);
  const pieces = left.length;
  let sum = 0;
  while (ours.length) {
    const next = left.filter((h) => ours.some((b) => h.bbox![0] < b[2] + wide && h.bbox![2] > b[0] - wide && h.bbox![1] < b[3] + up && h.bbox![3] > b[1] - up));
    left = left.filter((h) => !next.includes(h));
    sum += next.reduce((n, h) => n + h.size!.length!, 0);
    ours = next.map((h) => h.bbox!);
  }
  // The answer names a hundred of them; the shorter ones are only in the whole sum.
  return !left.length && pieces === all.hits.length ? all.length : sum || null;
}
async function waterFacts(p: Place, lang: Language, signal: AbortSignal): Promise<Fact[]> {
  const w = nearDict[lang];
  const river = p.class === 'river';
  const card = await onMap(p, river ? new Set(['river']) : WATER, lang, signal).catch(() => null);
  const at = card?.position ?? p.at;
  const dataset = datasets.get().current;
  const [forecast, depth, long, height] = await Promise.all([
    forecastAt(at, signal),
    card && !river ? depthOf(card, lang, signal) : null,
    card?.name && river && dataset ? lengthOf(card, card.dataset ?? dataset.id, lang, signal).catch(() => null) : null,
    dataset?.terrain && !card?.attrs.ele ? getElevations([at], dataset.id, signal).then((h) => h[0] ?? null, () => null) : null,
  ]);
  const ele = Number.parseFloat(card?.attrs.ele ?? '');
  const out: Fact[] = [];
  if (card?.area && !river) out.push({ id: 'area', label: w.area, value: card.area / 1e6, digits: card.area < 1e8 ? 1 : 0, unit: unitName('km2', lang) });
  if (long && long > 1000) out.push({ id: 'length', label: w.length, value: long / 1000, digits: 0, unit: unitName('km', lang) });
  if (depth !== null) out.push({ id: 'depth', label: w.depth, value: depth, digits: 0, unit: unitName('m', lang) });
  const above = Number.isFinite(ele) ? ele : height;
  if (above !== null && !river) out.push({ id: 'elevation', label: nanoDict[lang].facts.elevation, value: above, digits: 0, unit: unitName('m', lang) });
  return [...out, ...weatherOf(forecast, forecast?.times.find((x) => x.at >= Date.now() - 3 * 3_600_000)?.at, lang)];
}
const townsPeople = new Map<string, number | null>();
/** Of the tag of the place on the map. Asked once: "and at night?" is about the same town. */
export async function peopleOf(p: Place, lang: Language, signal: AbortSignal): Promise<number | null> {
  if (!TOWNS.has(p.class)) return null;
  const key = `${datasets.get().current?.id} ${p.class} ${p.name} ${p.at}`;
  const kept = townsPeople.get(key);
  if (kept !== undefined) return kept;
  const card = await onMap(p, TOWNS, lang, signal);
  const n = Number.parseInt((card?.attrs.population ?? '').replace(/[\s,]/g, ''), 10);
  if (townsPeople.size > 200) townsPeople.clear();
  townsPeople.set(key, n > 0 ? n : null);
  return n > 0 ? n : null;
}

/** What is known of a place in numbers; what is not known is left out. */
export async function factsOf(p: Place, lang: Language, signal: AbortSignal): Promise<Fact[]> {
  if (p.facts) return p.facts;
  if (p.land) return landFacts(p.land, lang);
  if (isLake(p) || p.class === 'river') return waterFacts(p, lang, signal);
  if (p.wide) return [];
  const d = nanoDict[lang].facts;
  const dataset = datasets.get().current;
  const [height, forecast, all] = await Promise.all([
    p.height ?? (dataset?.terrain ? getElevations([p.at], dataset.id, signal).then((h) => h[0] ?? null, () => null) : null),
    forecastAt(p.at, signal),
    isSummit(p) ? null : peopleOf(p, lang, signal).catch(() => undefined),
  ]);
  const out: Fact[] = [];
  // The town itself, and a square around it only when the map does not tell how many live there. `undefined`: it could not be asked.
  const people = all !== null || isSummit(p) ? null : await peopleIn(p.at, 20, signal);
  if (all) out.push({ id: 'population', label: d.population, value: all, digits: 0, unit: '' });
  if (people) out.push({ id: 'people', label: d.people, value: people, digits: 0, unit: '' });
  if (height !== null) out.push({ id: 'elevation', label: d.elevation, value: height, digits: 0, unit: unitName('m', lang) });
  return [...out, ...weatherOf(forecast, forecast?.times.find((x) => x.at >= Date.now() - 3 * 3_600_000)?.at, lang)];
}

/** What the forecast says of one of its hours. */
function weatherOf(forecast: PointForecast | null, at: number | undefined, lang: Language, note?: string): Fact[] {
  const values = forecast?.times.find((x) => x.at === at)?.values;
  return (['temperature', 'wind'] as const).flatMap((id): Fact[] => {
    const unit = forecast?.fields.find((f) => f.id === id)?.unit;
    return values?.[id] && unit ? [{ id, label: nanoDict[lang].facts[id], value: values[id].value, digits: 0, unit: unitName(unit, lang), ...(note && { note }) }] : [];
  });
}
/** Hours of a forecast stand no farther apart than this, ms. */
const GAP = 3.5 * 3_600_000;
export const nearestHour = <T extends { at: number }>(times: readonly T[], at: number): T | undefined => {
  const best = times.length ? times.reduce((a, b) => (Math.abs(b.at - at) < Math.abs(a.at - at) ? b : a)) : undefined;
  return best && Math.abs(best.at - at) <= GAP ? best : undefined;
};
/** The weather of a place at another hour, with the hour under each number. */
export async function weatherAt(place: LngLat, at: number, lang: Language, when: (at: number) => string, signal: AbortSignal): Promise<Fact[]> {
  const forecast = await forecastAt(place, signal);
  const hour = nearestHour(forecast?.times ?? [], at);
  return hour ? weatherOf(forecast, hour.at, lang, when(hour.at)) : [];
}
