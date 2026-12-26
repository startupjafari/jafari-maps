import type { Bounds, Language, LngLat } from '@jafari/maps';
import { nanoDict, type NanoDict } from '../../i18n/nano';
import { mindDict } from '../../i18n/nano-mind';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { getElevations, getFeature, type Hit, search } from '../../lib/api';
import { getForecast, type PointForecast } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { haversine } from '../../lib/geo';
import { frameOfShape, getBorders, getStatistics, newest, type Statistics, type Territory } from '../../lib/statistics';
import { getHexes } from '../analytics/api';
import { getFeed, getSummary, type Happening, type Kind } from '../command/model';
import { catalogStore } from '../layers/store';
import { modelsOf } from '../weather/store';
import { type Kind as Part, namedAs } from './names';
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
  /** Of a summit, as it was surveyed, m: a model of the relief smooths it away. */
  height?: number | null;
  /** A row of the file of the user with its own numbers: such a place is never shown to a model. */
  facts?: Fact[];
  /** What stands over the name instead of the class. */
  sub?: string;
  /** A sea, a range or a continent: the numbers of its middle say nothing of the whole. */
  wide?: boolean;
}
export const isSummit = (p: { class: string }) => p.class === 'peak' || p.class === 'volcano';
/** What people mean by a name rather than a shop that is called so. */
const NOTABLE = new Set(['country', 'region', 'city', 'town', 'village', 'peak', 'volcano', 'river', 'lake', 'reservoir', 'glacier', 'mountain_pass', 'airport']);
export const likeliest = (hits: readonly Hit[]): Hit | undefined => {
  const first = hits[0];
  if (!first || NOTABLE.has(first.class)) return first;
  return hits.find((h) => NOTABLE.has(h.class) && h.score > first.score - 0.05) ?? first;
};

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
  const hit = (topic === 'volcanoes' && hits.find(isSummit)) || likeliest(hits);
  if (!hit) return null;
  const place: Place = { name: hit.name || name, at: hit.position, class: hit.class, bounds: hit.bbox, land: null };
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
  const a = await getHexes({ dataset: dataset.id, bbox: squareAround(at, km), resolution: km > 10 ? 6 : 8, measure: 'population', layers: {}, words: {} }, signal).catch(() => null);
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

/** What is known of a place in numbers; what is not known is left out. */
export async function factsOf(p: Place, lang: Language, signal: AbortSignal): Promise<Fact[]> {
  if (p.facts) return p.facts;
  if (p.land) return landFacts(p.land, lang);
  if (p.wide) return [];
  const d = nanoDict[lang].facts;
  const dataset = datasets.get().current;
  const [height, forecast, people] = await Promise.all([
    p.height ?? (dataset?.terrain ? getElevations([p.at], dataset.id, signal).then((h) => h[0] ?? null, () => null) : null),
    forecastAt(p.at, signal),
    isSummit(p) ? null : peopleIn(p.at, 20, signal),
  ]);
  const out: Fact[] = [];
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
