import type { Bounds, LngLat } from '@jafari/maps';
import { t } from '../../i18n';
import { className } from '../../i18n/classes';
import { nanoDict } from '../../i18n/nano';
import { tellDict } from '../../i18n/nano-tell';
import { date, num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { isAbort, search } from '../../lib/api';
import { getMarks, getThing, type Mark, nameOf, type ThingCard } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { boundsOf, haversine } from '../../lib/geo';
import { frameOfShape, getBorders, newest } from '../../lib/statistics';
import type { Happening } from '../command/model';
import { catalogStore } from '../layers/store';
import { type Area, areaOf, countEvents, eventsIn, landIn, residents, summitPlace, valuesOf, whereWas } from './answers';
import { capitalOf } from './capitals';
import { citiesOf } from './cities';
import { countries, eventName, type Fact, factsOf, factText, find, happenings, magnitude, type Place, WORLD_STATISTICS } from './facts';
import { forms, type Topic } from './plan';
import { apart } from './show';
import { SUMMITS, type Summit } from './summits';
import type { Chapter, Doing } from './turns';

export type Theme = 'volcanoes' | 'quakes' | 'fires' | 'heritage' | 'lakes' | 'summits';

const HERITAGE = 'unesco-world-heritage';
const LAKES = 'globathy-lakes-world';
const VOLCANOES = 'ncei-volcanoes';
const ERUPTING = 'erupting-volcanoes';
/** Whose data they are, as short as under other answers. */
const WHO: Partial<Record<string, string>> = { [HERITAGE]: 'UNESCO', [LAKES]: 'GLOBathy, HydroLAKES', [VOLCANOES]: 'NOAA NCEI', [ERUPTING]: 'VAAC, USGS' };
const OSM = '© OpenStreetMap';
/** One slow source must not hold the whole story; its chapter is left out. */
const PATIENCE = 9000;
/** Places between the first and the last look at a country: with these the story takes about a minute and a half. */
const MIDDLE = 5;

const datasetId = () => datasets.get().current?.id ?? '';
const layerOf = (id: string) => catalogStore.get().catalog?.layers.find((l) => l.id === id && !l.closed && l.status !== 'empty' && l.status !== 'unavailable');
/** What cannot be found out in time is not told of. */
const known = <T>(p: Promise<T>, ms = PATIENCE): Promise<T | null> =>
  Promise.race([p.catch((e): null => { if (isAbort(e)) throw e; return null; }), new Promise<null>((r) => setTimeout(r, ms, null))]);
const native = (name: string, lang: string) => lang === 'en' || /[\u0400-\u04ff]/.test(name);
const valueIn = (facts: readonly Fact[], id: string, lang: Doing['lang']) => {
  const f = facts.find((x) => x.id === id);
  return f ? factText(f, lang).replace('-', '−') : '';
};

// ------------------------------------------------------------------ places --
/** A town of the index in a country by its name; the index may know others that are called so. */
async function townIn(name: string, area: Area, d: Doing): Promise<Place | null> {
  for (const q of forms(name).slice(0, 2)) {
    const hit = (await search({ q, lang: d.lang, limit: 8, bbox: area.box, dataset: datasetId() }, d.signal)).find((h) => ['city', 'town', 'village'].includes(h.class) && h.score > 0.78 && area.has(h.position));
    if (hit) return { name: hit.name || name, at: hit.position, class: hit.class, bounds: hit.bbox, land: null };
  }
  return null;
}
interface Town {
  place: Place;
  /** Of its tag, when it has one. */
  people: number | null;
}
const townOf = async (place: Place, d: Doing): Promise<Town> => {
  const r = await known(residents(place.name, place.at, d));
  return { place: r ? { ...place, name: r.place.name, at: r.place.at } : place, people: r?.n ?? null };
};

async function cityChapter({ place, people }: Town, what: string, d: Doing): Promise<Chapter> {
  const { lang, signal } = d;
  const say = tellDict[lang];
  const facts = (await known(factsOf(place, lang, signal))) ?? [];
  const [warm, wind] = [valueIn(facts, 'temperature', lang), valueIn(facts, 'wind', lang)];
  return {
    place, title: place.name, sub: what.replace(/\.$/, ''),
    say: [what, people && say.people(num(lang, people)), warm && wind && say.weather(warm, wind)].filter(Boolean).join(' '),
    facts: [...(people ? [{ id: 'population', label: nanoDict[lang].facts.population, value: people, digits: 0, unit: '' }] : []), ...facts.filter((f) => !(people && (f.id === 'people' || f.id === 'population')))],
    note: say.data([OSM, ...(people ? [] : ['Kontur']), ...(warm ? ['ECMWF'] : [])].join(', ')),
  };
}

async function summitChapter(s: Summit, d: Doing): Promise<Chapter | null> {
  const p = await known(summitPlace(s, d));
  if (!p?.height) return null;
  const { lang } = d;
  const height: Fact = { id: 'elevation', label: nanoDict[lang].facts.elevation, value: p.height, digits: 0, unit: unitName('m', lang) };
  return { place: p, title: p.name, sub: className('peak', lang), say: tellDict[lang].height(factText(height, lang)), facts: [height], note: tellDict[lang].data(OSM) };
}

const cardOf = (layer: string, id: string, d: Doing) => known(getThing({ source: layer, id }, d.lang, d.signal));
const propOf = (c: ThingCard, id: string) => c.props.find((p) => p.id === id)?.value ?? null;
/** A window of a layer, fine enough for every object to have a mark of its own. */
const marksOf = async (layer: string, bbox: Bounds, d: Doing, zoom = 14): Promise<Mark[]> => {
  const [id] = layer.split(':');
  if (!layerOf(id!)) return [];
  const all = await getMarks({ dataset: datasetId(), layers: [layer], bbox, zoom, among: 1, beside: [], q: '', lang: d.lang }, d.signal);
  return Object.values(all).flatMap((l) => l.marks);
};
/** UNESCO counts its list on: the lower the number, the longer a site is known. */
const oldest = (marks: readonly Mark[]) => marks.filter((m) => m.id && m.name && Number(m.id)).sort((a, b) => Number(a.id) - Number(b.id));

async function heritageChapter(m: Mark, all: number, d: Doing): Promise<Chapter | null> {
  const { lang } = d;
  const say = tellDict[lang];
  const card = await cardOf(HERITAGE, m.id!, d);
  if (!card) return null;
  const since = String(propOf(card, 'since') ?? '');
  // A park is looked at from afar, a monument from its roofs.
  const look = card.category?.id === 'cultural' && !/парк|заповедник|саябақ|қорық|park|reserve|landscape|ландшафт/i.test(m.name) ? undefined : { zoom: 11.4, bearing: 20 };
  return {
    place: { name: m.name, at: m.at, class: 'place', bounds: null, land: null, sub: nanoDict[lang].topics.heritage }, title: m.name, sub: nanoDict[lang].topics.heritage,
    say: [say.heritage(since), all > 1 && say.heritageAll(num(lang, all))].filter(Boolean).join(' '),
    facts: [...(all > 1 ? [{ id: 'sites', label: say.sitesLabel, value: all, digits: 0, unit: '' }] : [])],
    note: say.data(WHO[HERITAGE]!), look,
  };
}

/** The table has names in English and the place where the water leaves; the index of the map has the lake itself. */
async function lakeChapter(card: ThingCard, d: Doing): Promise<Chapter | null> {
  const { lang, signal } = d;
  const say = tellDict[lang];
  const depth = propOf(card, 'depth');
  const name = card.names.en;
  // Measured depths of the table are whole metres. The rest is worked out from the shores and may be ten times too much (Kara-Bogaz-Gol: 451 m).
  if (typeof depth !== 'number' || !Number.isInteger(depth) || !name) return null;
  const [x, y] = card.position;
  const hits = await known(search({ q: name, lang, limit: 8, dataset: datasetId() }, signal));
  const inside = (b: Bounds | null) => !!b && x > b[0] - 0.4 && x < b[2] + 0.4 && y > b[1] - 0.4 && y < b[3] + 0.4;
  const hit = hits?.find((h) => ['lake', 'reservoir'].includes(h.class) && inside(h.bbox) && native(h.name, lang));
  if (!hit) return null;
  // The panel says already that it is a lake.
  const title = hit.name.replace(/ \((?:озеро|көл|көлі|lake)\)$/i, '');
  const fact: Fact = { id: 'depth', label: say.depthLabel, value: depth, digits: 0, unit: unitName('m', lang) };
  return {
    place: { name: title, at: hit.position, class: 'region', bounds: hit.bbox, land: null, sub: className('lake', lang) }, title, sub: className('lake', lang),
    say: say.depth(factText(fact, lang)), facts: [fact], note: say.data(WHO[LAKES]!),
  };
}
/** The largest lakes stand first in the catalogue; of them the deepest. */
async function deepLakes(bbox: Bounds, has: Area['has'], most: number, d: Doing): Promise<ThingCard[]> {
  const marks = (await known(marksOf(`${LAKES}:deep`, bbox, d, 9))) ?? [];
  const some = oldest(marks).filter((m) => has(m.at)).slice(0, most);
  const cards = await Promise.all(some.map((m) => cardOf(LAKES, m.id!, d)));
  return cards.filter((c) => c !== null && Number.isInteger(propOf(c, 'depth'))).map((c) => c!).sort((a, b) => Number(propOf(b, 'depth')) - Number(propOf(a, 'depth')));
}
async function firstOf<T, R>(list: readonly T[], make: (x: T) => Promise<R | null>): Promise<R | null> {
  for (const x of list) {
    const r = await make(x);
    if (r) return r;
  }
  return null;
}

/** What happens there now, within its borders. */
async function nowChapter(place: Place, d: Doing, km: number): Promise<Chapter | null> {
  const { lang, signal } = d;
  const say = tellDict[lang];
  const [sea, ground] = await Promise.all([areaOf(place, km, 100), areaOf(place, km)]);
  const of = (kind: 'earthquake' | 'fire', area: Area, days: number) => known(countEvents(area, kind, days, signal));
  const [quakes, strong, fires] = await Promise.all([
    layerOf('usgs-earthquakes') ? of('earthquake', sea, 30) : null,
    layerOf('usgs-earthquakes') ? known(eventsIn(sea, 'earthquake', 30, signal)) : null,
    layerOf('firms-viirs-world') ? of('fire', ground, 1) : null,
  ]);
  if (quakes === null && fires === null) return null;
  const n = Math.max(quakes ?? 0, strong?.length ?? 0);
  const first = strong?.[0];
  const facts: Fact[] = [];
  if (quakes !== null) facts.push({ id: 'earthquake', label: nanoDict[lang].events.earthquake, value: n, digits: 0, unit: '' });
  if (first?.value != null) facts.push({ id: 'strongest', label: nanoDict[lang].events.strongest, value: first.value, digits: 1, unit: '', sign: 'M\u00A0' });
  if (fires !== null) facts.push({ id: 'fire', label: nanoDict[lang].events.fire, value: fires, digits: 0, unit: '' });
  return {
    place, title: say.now, sub: place.name,
    say: [quakes !== null && (n ? say.quakes(num(lang, n), first ? magnitude(first, lang) : '') : say.noQuakes), fires !== null && (fires ? say.fires(num(lang, fires)) : say.noFires)].filter(Boolean).join(' '),
    facts, note: say.data([quakes !== null && 'USGS', fires !== null && 'NASA FIRMS'].filter(Boolean).join(', ')),
    topic: n ? 'quakes' : fires ? 'fires' : null,
  };
}
const endChapter = (title: string, place: Place | null, middle: readonly Chapter[], d: Doing): Chapter => {
  const say = tellDict[d.lang];
  const names = [...new Set(middle.flatMap((c) => (c.place?.class === 'country' || !c.place ? [] : [c.title])))];
  return { place, title, sub: say.end, say: names.length ? say.told(names.join(', ')) : '', facts: [], far: true, topic: null };
};
/** Enough of them for a story, the first ones before the others and in the order they were given in. */
const chosen = (list: readonly (Chapter | null)[], most: number) => {
  const out: Chapter[] = [];
  for (const c of list) if (c && out.length < most && !out.some((x) => x.title === c.title || (x.place && c.place && x.place.class === c.place.class && haversine(x.place.at, c.place.at) < 3000))) out.push(c);
  return out;
};

// ------------------------------------------------------------------ stories --
async function landChapters(place: Place, d: Doing): Promise<Chapter[]> {
  const { lang, signal } = d;
  const say = tellDict[lang];
  const land = place.land!;
  const s = (await countries())!;
  const area = await areaOf(place, 0);
  const i = s.indicators.find((x) => x.id === 'population');
  const people = i && newest(land, i);
  const size = valuesOf(s, 'area')?.list.find((v) => v.u === land)?.value;
  const areaFact: Fact | null = size ? { id: 'area', label: say.areaLabel, value: size, digits: 0, unit: t().units.km2 } : null;
  const numbers = (await known(factsOf(place, lang, signal))) ?? [];
  const opening: Chapter = {
    place, title: place.name, sub: say.country,
    say: people && areaFact ? say.land(num(lang, people.value), factText(areaFact, lang)) : people ? say.people(num(lang, people.value)) : '',
    // Its label says that these are people, and two long numbers stand side by side.
    facts: [...numbers.slice(0, 1).map((f) => ({ ...f, unit: '' })), ...(areaFact ? [areaFact] : []), ...numbers.slice(1, 3)], note: say.data('World Bank'), topic: null,
  };

  const towns = async (): Promise<(Chapter | null)[]> => {
    const called = capitalOf(Object.values(land.names), lang);
    const list = citiesOf(land.code).slice(0, 4);
    const near = (a: LngLat, b: LngLat) => haversine(a, b) < 30_000;
    const [listed, at] = await Promise.all([Promise.all(list.map((c) => townOf({ name: c.names[lang], at: c.at, class: 'city', bounds: null, land: null }, d))), called ? known(townIn(called, area, d)) : null]);
    const capital = at ? (listed.find((x) => near(x.place.at, at.at)) ?? (await townOf(at, d))) : null;
    const all = capital && !listed.includes(capital) ? [capital, ...listed] : listed;
    // Without one of them another would be called the largest.
    const sure = list.length > 1 && all.every((x) => x.people);
    const first = sure ? all.reduce((a, b) => (b.people! > a.people! ? b : a)) : list.length > 1 || (list.length && listed[0] !== capital) ? listed[0]! : null;
    return Promise.all([
      capital && cityChapter(capital, first === capital && sure ? say.both : say.capital, d),
      first && first !== capital ? cityChapter(first, sure ? say.largest : say.big, d) : null,
    ]);
  };
  const sites = async (): Promise<(Chapter | null)[]> => {
    const marks = ((await known(marksOf(HERITAGE, area.box, d))) ?? []).filter((m) => area.has(m.at));
    const n = marks.reduce((x, m) => x + m.n, 0);
    const list = oldest(marks).sort((a, b) => Number(native(b.name, lang)) - Number(native(a.name, lang)));
    const culture = list.find((m) => m.category === 'cultural');
    const nature = list.find((m) => m.category !== 'cultural');
    return Promise.all([culture ?? nature, culture && nature].map((m, k) => (m ? heritageChapter(m, k ? 0 : n, d) : null)));
  };
  const lake = async () => firstOf((await deepLakes(area.box, area.has, 8, d)).slice(0, 4), (c) => lakeChapter(c, d));
  const [cities, summit, water, [culture, nature] = [], now] = await Promise.all([
    // A country without its capital is no story: a busy server is waited for.
    known(towns(), 2.5 * PATIENCE).then((x) => x ?? []),
    firstOf(SUMMITS.filter((x) => x.of.includes(land.code)).slice(0, 1), (x) => summitChapter(x, d)),
    known(lake()),
    known(sites()).then((x) => x ?? []),
    known(nowChapter(place, d, 0)),
  ]);
  // By importance they are chosen, by their kind they stand.
  const order = [...cities, summit, water, culture ?? null, nature ?? null];
  const picked = new Set(chosen([...cities, culture ?? null, summit, water, nature ?? null], MIDDLE));
  const middle = order.filter((c) => c !== null).filter((c) => picked.has(c));
  return [opening, ...middle, ...(now ? [now] : []), endChapter(place.name, place, middle, d)];
}

/** Of a town or another place: itself, what is remarkable around, and what happens there. */
async function placeChapters(place: Place, d: Doing): Promise<Chapter[]> {
  const { lang, signal } = d;
  const say = tellDict[lang];
  const REACH = 250_000;
  const box = boundsOf([[place.at[0] - 3, Math.max(-84, place.at[1] - 2.3)], [place.at[0] + 3, Math.min(84, place.at[1] + 2.3)]])!;
  const has = (p: LngLat) => haversine(p, place.at) < REACH;
  const isTown = ['city', 'town', 'village'].includes(place.class);
  const first = async (): Promise<Chapter> => {
    if (isTown) return { ...(await cityChapter(await townOf(place, d), '', d)), sub: say.place };
    const facts = (await known(factsOf(place, lang, signal))) ?? [];
    const h = facts.find((f) => f.id === 'elevation');
    return { place, title: place.name, sub: say.place, say: h ? say.height(factText(h, lang)) : '', facts, note: say.data(OSM) };
  };
  const [opening, sites, summit, water, now] = await Promise.all([
    first(),
    known(marksOf(HERITAGE, box, d).then((l) => Promise.all(oldest(l.filter((m) => has(m.at))).sort((a, b) => haversine(a.at, place.at) - haversine(b.at, place.at)).slice(0, 2).map((m) => heritageChapter(m, 0, d))))).then((x) => x ?? []),
    firstOf(SUMMITS.filter((s) => has(s.at) && haversine(s.at, place.at) > 3000).slice(0, 1), (s) => summitChapter(s, d)),
    known(deepLakes(box, has, 4, d).then((l) => firstOf(l.slice(0, 2), (c) => lakeChapter(c, d)))),
    known(nowChapter(place, d, 300)),
  ]);
  const middle = chosen([opening, ...sites, summit, water], MIDDLE);
  return [...middle, ...(now ? [{ ...now, title: say.now, place: { ...place, class: 'region', bounds: box } }] : []), endChapter(place.name, place, middle, d)];
}

/** `false`: the name is of no country, and a place was not asked for. */
export async function nameStory(name: string, any: boolean, d: Doing): Promise<boolean> {
  const s = await countries();
  const land = s && landIn(name, s.units);
  if (land) {
    const borders = await getBorders(WORLD_STATISTICS, datasetId(), d.signal).catch(() => ({}) as Awaited<ReturnType<typeof getBorders>>);
    await d.story(landChapters({ name: land.names[d.lang] ?? name, at: land.at, class: 'country', bounds: frameOfShape(borders[land.code]), land }, d));
    return true;
  }
  if (!any) return false;
  const place = await find(name, d.lang, null, d.signal);
  // The search says what it has not found.
  if (!place) await d.run({ do: 'fly', places: [name], topic: null });
  else await placeStory(place, d);
  return true;
}
export const placeStory = (place: Place, d: Doing) => d.story(place.land ? landChapters(place, d) : placeChapters(place, d));

const eventChapter = async (e: Happening, topic: Topic, d: Doing): Promise<Chapter> => {
  const { lang } = d;
  const say = tellDict[lang];
  const name = (await known(whereWas(e, d))) || eventName(e, lang) || nanoDict[lang].topics[topic];
  const fact: Fact | null = e.value === null ? null : topic === 'quakes' ? { id: 'strongest', label: magnitudeLabel(lang), value: e.value, digits: 1, unit: '' } : { id: 'power', label: say.power('').replace(/[\s—:.]+$/, ''), value: e.value, digits: 0, unit: unitName('MW', lang) };
  return {
    place: { name, at: e.position, class: 'event', bounds: null, land: null }, title: name, sub: `${nanoDict[lang].topics[topic]} · ${date(lang, e.at, true)}`,
    say: fact ? (topic === 'quakes' ? say.magnitude : say.power)(factText(fact, lang)) : '', facts: fact ? [fact] : [],
    note: say.data(topic === 'quakes' ? 'USGS' : 'NASA FIRMS'), topic,
  };
};
const magnitudeLabel = (lang: Doing['lang']) => tellDict[lang].magnitude('').replace(/[\s—:.]+$/, '');

/** Some of a kind from different ends of the Earth. */
function spread(marks: readonly Mark[], most: number): Mark[] {
  const out: Mark[] = [];
  for (const m of marks) if (out.length < most && out.every((x) => haversine(x.at, m.at) > 3_000_000)) out.push(m);
  return out;
}
const WORLD: Bounds = [-180, -85, 180, 85];

async function themeChapters(theme: Theme, d: Doing): Promise<Chapter[]> {
  const { lang, signal } = d;
  const say = tellDict[lang];
  const world = (text: string, facts: Fact[], who: string, topic: Topic | null): Chapter => ({ place: null, title: say.themes[theme], sub: say.whole, say: text, facts, note: say.data(who), topic });
  const whole = (first: Chapter, middle: (Chapter | null)[]) => {
    const list = chosen(middle, MIDDLE);
    return list.length ? [first, ...list, endChapter(say.themes[theme], null, list, d)] : [];
  };
  if (theme === 'quakes' || theme === 'fires') {
    const { facts, top } = await happenings(theme, null, lang, signal);
    if (!facts.length) return [];
    const n = factText(facts[0]!, lang);
    const text = theme === 'quakes' ? say.quakes(n, top[0] ? magnitude(top[0], lang) : '') : say.fires(n);
    return whole(world(text, facts, theme === 'quakes' ? 'USGS' : 'NASA FIRMS', theme), await Promise.all(apart(top, 4).map((e) => eventChapter(e, theme, d))));
  }
  if (theme === 'volcanoes') {
    const layer = layerOf(ERUPTING);
    const now = ((await known(marksOf(ERUPTING, WORLD, d))) ?? []).filter((m) => m.id && m.category !== 'ended');
    const all = layerOf(VOLCANOES)?.count ?? 0;
    const facts: Fact[] = [...(all ? [{ id: 'all', label: say.volcanoesLabel, value: all, digits: 0, unit: '' }] : []), { id: 'volcano', label: nanoDict[lang].events.volcano, value: now.length, digits: 0, unit: '' }];
    const list = await Promise.all(
      [...now].sort((a, b) => (b.size ?? 0) - (a.size ?? 0)).filter((m, k, l) => l.findIndex((x) => haversine(x.at, m.at) < 700_000) === k).slice(0, MIDDLE).map(async (m): Promise<Chapter> => {
        const what = nameOf(layer?.categories.find((c) => c.id === m.category)?.names ?? {}, lang, '');
        const own = lang === 'en' ? null : (await known(search({ q: m.name, lang, limit: 5, dataset: datasetId(), bbox: [m.at[0] - 0.3, m.at[1] - 0.3, m.at[0] + 0.3, m.at[1] + 0.3] }, signal)))?.find((h) => ['volcano', 'peak'].includes(h.class) && native(h.name, lang));
        const place: Place = { name: own?.name ?? m.name, at: m.at, class: 'volcano', bounds: null, land: null };
        const [h] = ((await known(factsOf(place, lang, signal))) ?? []).filter((f) => f.id === 'elevation' && f.value > 0);
        return { place, title: place.name, sub: nanoDict[lang].topics.volcanoes, say: [what && `${what}.`, h && say.height(factText(h, lang))].filter(Boolean).join(' '), facts: h ? [h] : [], note: say.data(WHO[ERUPTING]!), topic: 'volcanoes' };
      }),
    );
    return whole(world(say.volcanoes(num(lang, all), num(lang, now.length)), facts, `${WHO[VOLCANOES]}, ${WHO[ERUPTING]}`, 'volcanoes'), list);
  }
  if (theme === 'heritage') {
    const marks = (await known(marksOf(HERITAGE, WORLD, d))) ?? [];
    const n = layerOf(HERITAGE)?.count ?? 0;
    const some = spread(oldest(marks).filter((m) => native(m.name, lang)), MIDDLE);
    return whole(world(say.sites(num(lang, n)), [{ id: 'sites', label: say.sitesLabel, value: n, digits: 0, unit: '' }], WHO[HERITAGE]!, 'heritage'), await Promise.all(some.map((m) => heritageChapter(m, 0, d))));
  }
  if (theme === 'lakes') {
    const cards = await deepLakes(WORLD, () => true, 24, d);
    return whole(world(say.lakes, [], WHO[LAKES]!, null), await Promise.all(cards.slice(0, MIDDLE + 2).map((c) => lakeChapter(c, d))));
  }
  // One of each part of the world.
  const parts = ['asia', 'south', 'north', 'africa', 'europe'] as const;
  return whole(world(say.summits, [], OSM, null), await Promise.all(parts.map((p) => firstOf(SUMMITS.filter((s) => s.of.includes(p)).slice(0, 1), (s) => summitChapter(s, d)))));
}
export const themeStory = (theme: Theme, d: Doing) => d.story(themeChapters(theme, d));
