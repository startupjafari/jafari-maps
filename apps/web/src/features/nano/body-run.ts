import type { Language, LngLat, Playback, Shot } from '@jafari/maps';
import { Globe, Search } from 'lucide-react';
import { t } from '../../i18n';
import { className } from '../../i18n/classes';
import { type BodyDict, bodyDict } from '../../i18n/nano-body';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { api, type Hit, isAbort, search } from '../../lib/api';
import { can } from '../../lib/data';
import { nav } from '../../lib/nav';
import { placeText } from '../../lib/place';
import { cameraStore, freeCentre, mapArea } from '../../map/controller';
import { type BodyNow, bodyNow, chooseMission, circle, clearLayers, flyOver, lookAtEarth, putLayer, setFlat, setHeights, setLight, setLook, setMoment, showMissions, type Side, takeLayer } from '../planet/actions';
import { type BodyFact, type BodyLayer, type BodyObject, getMissions, getObject, getValues, type Landing, type Missions, say, type Words } from '../planet/api';
import { skyOf, whole, zoomOn } from '../planet/body';
import { craftAt, since, until } from '../planet/ephemeris';
import { distance, parsePlace, phaseName, phaseOf, skyAt, solarTime, between } from '../planet/geo';
import { momentNow } from '../planet/moment';
import { LANDINGS, orbitKey, TRACKS } from '../planet/store';
import { AHEAD, sunTimes } from '../planet/suntimes';
import { amountOf, factTextOf, readingOf } from '../planet/words';
import { type BodyAsk, type FactKey, isQuestion, type LayerWish, missionIn, type MissionFilter, type MissionName, readOnBody, variants } from './body-read';
import type { Fact, Place } from './facts';
import { answerLast, askKnow, tell, tongue } from './know';
import { fold } from './names';
import { lookOf, readSelfAsk } from './self-read';
import type { Scene } from './show';
import { nano, onBody, type Spot } from './store';
import type { Answer, Doing, How } from './turns';
import { did } from './undo';

/*
 * Jafari Nano on the map of another body: what the rules have read (body-read.ts) is shown and counted here with the functions and the data
 * of that map. A number that is not in the data is not told.
 */

/** What show.ts does for it: the panel, the camera and the way back are the same as on the Earth. */
export interface BodyStage {
  show(scenes: Scene[], versus?: boolean): Promise<void>;
  fly(what: Shot[] | Playback | null): Promise<void>;
  /** These layers over what the user has; they go with Nano. */
  dress(ids: readonly string[]): void;
  /** What is on the map now stays when Nano is closed. */
  lasting(): void;
  line(points: LngLat[] | null): void;
  travel(to: string | null, then: string): void;
}
interface Here {
  d: Doing;
  stage: BodyStage;
  now: BodyNow;
  w: BodyDict;
  lang: Language;
}

/** The body itself in the encyclopedia (Wikidata): a question without a subject is about it. */
const SELF: Record<string, number> = { moon: 405 };

export async function answerOnBody(text: string, d: Doing, stage: BodyStage): Promise<void> {
  const now = await bodyNow();
  if (!now) return d.fail();
  const x: Here = { d, stage, now, w: bodyDict[d.lang], lang: d.lang };
  const look = lookOf(text);
  if (look && ('language' in look || ['midnight', 'light', 'system'].includes(look.style))) return (await import('./self')).carrySelf({ do: 'switch', list: [{ on: true, what: text }] }, d);
  const ask = readOnBody(text);
  if (ask?.do !== 'reset') {
    const self = readSelfAsk(text);
    if (self && ['why', 'undo', 'many'].includes(self.do)) return (await import('./self')).carrySelf(self, d);
  }
  if (ask && (await carry(ask, x))) return;
  if (!d.signal.aborted) await guess(text, x);
}

/** `false`: the words were read, and there is nothing of that name: perhaps they mean something else. */
async function carry(ask: BodyAsk, x: Here): Promise<boolean> {
  const { d, stage, now, w } = x;
  const sure = async (work: Promise<void> | void) => (await work, true);
  switch (ask.do) {
    case 'hello': return sure(d.answer({ title: w.hello[0]!, text: w.hello[1]! }));
    case 'thanks': return sure(d.answer({ title: w.thanks, text: '' }));
    case 'skills': return sure(d.answer({ title: w.skills.title, text: w.skills.text, rows: w.skills.rows.map(([name, ask]) => ({ name, value: ask, ask })) }));
    case 'clear': {
      await clearLayers();
      stage.lasting();
      return sure(d.answer({ title: w.layersOff, text: '' }));
    }
    case 'reset': {
      setMoment(null);
      setLight(true);
      setFlat(false);
      higher(1, d);
      stage.lasting();
      return sure(d.answer({ title: w.reset, text: w.resetText }));
    }
    case 'flat': {
      setFlat(ask.flat);
      stage.lasting();
      return sure(d.answer({ title: w.flat[ask.flat ? 0 : 1]!, text: '' }));
    }
    case 'sun': {
      setLight(ask.on);
      stage.lasting();
      return sure(d.answer({ title: w.sun[ask.on ? 0 : 1]!, text: w.sunText[ask.on ? 0 : 1]! }));
    }
    case 'heights': {
      higher(ask.times, d);
      return sure(d.answer({ title: ask.times > 1 ? w.raised(num(x.lang, ask.times)) : w.natural, text: w.raisedText }));
    }
    case 'look': {
      const layer = now.info.layers.find((l) => (ask.look === 'picture' ? l.base : !l.base && l.group === 'relief'));
      if (!layer || !(await setLook(layer.id))) return sure(d.answer({ title: layer ? w.tooMany : w.noLayer, text: '' }));
      stage.lasting();
      return sure(d.answer({ title: w.looks[ask.look], text: say(layer.caveat, x.lang), ...sourced([layer], x) }));
    }
    case 'side': return sure(side(ask.side, x));
    case 'layers': return sure(ask.on ? layersOn(ask.list, ask.lasting, x) : layersOff(ask.list, x));
    case 'weather-none': return sure(noWeather(x));
    case 'weather': {
      const spot = await find(ask.place, x);
      if (!spot) return sure(earthly(x));
      return sure(facts(spot, ['temperature'], [], x));
    }
    case 'earthly': {
      if (ask.way && ask.places.length > 1) {
        const ends = await Promise.all(ask.places.slice(0, 2).map((p) => find(p, x)));
        if (ends.every((e) => e !== null)) return sure(apart(ends[0]!, ends[1]!, x, w.noRoads));
      }
      return sure(earthly(x));
    }
    case 'place': return places(ask, x);
    case 'fact': {
      const spot = await spotOf(ask.place, x);
      if (spot) return sure(facts(spot, ask.facts, ask.kinds, x));
      return ask.place ? sure(missing(ask.place, x)) : false;
    }
    case 'distance': {
      if (ask.places.length < 2) return sure(d.answer({ title: w.needTwo[0]!, text: w.needTwo[1]! }));
      const ends = await Promise.all(ask.places.map((p) => spotOf(p, x, true)));
      const lost = ends.findIndex((e) => !e);
      if (lost >= 0) return sure(missing(ask.places[lost] ?? '', x));
      return sure(apart(ends[0]!, ends[1]!, x));
    }
    case 'compare': {
      const found = await Promise.all(ask.places.map((p) => find(p, x)));
      const lost = found.findIndex((e) => !e);
      if (lost >= 0) return sure(missing(ask.places[lost]!, x));
      stage.dress([]);
      return sure(stage.show(await Promise.all(found.map((s) => sceneOf(s!, x))), true));
    }
    case 'rank': return sure(rank(ask, x));
    case 'count': return sure(count(ask.class, x));
    case 'mission': return sure(mission(ask.mission, x));
    case 'missions': return sure(ask.on ? missions(ask.filter, x) : showMissions({ landings: false }).then(() => (stage.lasting(), d.answer({ title: w.missionsOff, text: '' }))));
    case 'tracks': return sure(ask.on ? tracks(ask.mission, x) : showMissions({ tracks: false }).then(() => (stage.lasting(), d.answer({ title: w.tracksOff, text: '' }))));
    case 'orbits': return sure(orbits(x));
    case 'light': {
      const spot = await spotOf(ask.place, x, true);
      if (!spot) return ask.place ? sure(missing(ask.place, x)) : false;
      return sure(light(spot, ask.at, ask.now, x));
    }
    case 'phase': return sure(phase(x));
    case 'when': return sure(when(ask.what, x));
    case 'flight': {
      const spot = await spotOf(ask.place, x, true);
      if (!spot) return ask.place ? sure(missing(ask.place, x)) : false;
      return sure(flight(spot, ask.round, x));
    }
    case 'earth': {
      const spot = await spotOf(ask.place, x, true);
      if (!spot) return ask.place ? sure(missing(ask.place, x)) : false;
      return sure(toEarth(spot, x));
    }
  }
}

let raised = 1;
function higher(times: number, d: Doing) {
  const was = raised;
  if (was === times) return;
  setHeights((raised = times));
  did({ what: d.text, undo: () => void setHeights((raised = was)) });
}

// ------------------------------------------------------------------ sources --

const nameOfSource = (s: { attribution?: string; product?: string; id: string } | null | undefined) => s?.attribution ?? s?.product ?? s?.id ?? '';
const unique = (list: readonly string[]) => [...new Set(list.filter(Boolean))];
/** Whose the layers are, of what time, how they were made and what is to be kept in mind. */
function sourced(layers: readonly BodyLayer[], x: Here, more: { method?: string; limits?: string } = {}): Pick<Answer, 'note' | 'how'> {
  const how: How = {
    sources: layers.map((l) => ({ name: nameOfSource(l.source), ...(l.acquired?.length && { at: l.acquired.map((a) => a.slice(0, 10)).join(' – ') }) })),
    method: [more.method, ...layers.map((l) => say(l.processing, x.lang))].filter(Boolean).join(' ') || undefined,
    limits: [more.limits, ...unique(layers.map((l) => say(l.caveat, x.lang)))].filter(Boolean).join(' ') || undefined,
  };
  return { note: x.w.sources(unique(how.sources.map((s) => s.name)).join('; ')), how };
}
const signed = (names: readonly string[], x: Here, how: Omit<How, 'sources'> = {}): Pick<Answer, 'note' | 'how'> => ({ note: x.w.sources(unique(names).join('; ')), how: { ...how, sources: unique(names).map((name) => ({ name })) } });

// ------------------------------------------------------------------- places --

const SURE = 0.7;
/** A place by its name, its coordinates or its craft; `null`: there is none. */
async function find(name: string, x: Here): Promise<Spot | null> {
  const point = parsePlace(name);
  if (point) return at(point, x);
  const craft = missionIn(name) ?? (/^[a-z0-9]+(?:-[a-z0-9]+)*-\d+$/.test(name) ? byId(name) : null);
  if (craft) {
    const site = sitesOf(craft, await missionsOf(x))[0];
    if (site) return spotAt(site, x);
  }
  if (!can(x.now.dataset, 'search')) return null;
  const forms = variants(name);
  const found = await Promise.all(forms.map((q) => search({ q, lang: x.lang, dataset: x.now.dataset.id, limit: 5 }, x.d.signal)));
  const all = found.flatMap((hits, i) => hits.filter((h) => h.class !== 'coordinate').map((hit) => ({ hit, exact: same(hit.name, forms[i]!) ? 1 : 0, i })));
  all.sort((a, b) => b.exact - a.exact || b.hit.score - a.hit.score || a.i - b.i);
  const best = all[0];
  if (!best || (!best.exact && best.hit.score < SURE)) return null;
  return ofObject(best.hit, x);
}
const byId = (id: string): MissionName => {
  const m = /^(.+)-(\d+)$/.exec(id)!;
  return { stem: m[1]!, number: Number(m[2]) };
};
const same = (a: string, b: string) => fold(a).replace(/[^\p{L}\p{N}]+/gu, ' ').trim() === fold(b).replace(/[^\p{L}\p{N}]+/gu, ' ').trim();

const cards = new Map<string, BodyObject>();
async function card(id: string, x: Here): Promise<BodyObject | null> {
  const key = `${x.now.dataset.version} ${id}`;
  const kept = cards.get(key);
  if (kept) return kept;
  const o = await getObject(x.now.id, id, x.d.signal).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
  if (o) cards.set(key, o);
  return o;
}
const metres = (f: BodyFact | undefined) => (typeof f?.value === 'number' ? f.value : null);
async function ofObject(h: Pick<Hit, 'id' | 'name' | 'position' | 'class'>, x: Here): Promise<Spot> {
  const f = (await card(h.id, x))?.facts ?? {};
  return { name: h.name, at: h.position, id: h.id, class: h.class, size: metres(f.diameter_m) ?? metres(f.size_m) ?? metres(f.length_m) };
}
function at(p: LngLat, x: Here, name = ''): Spot {
  const place = placeText(x.lang)(p, 2);
  return { name: name ? `${name}, ${place}` : place, at: p, size: null, id: null, class: 'coordinate' };
}
const spotAt = (l: Landing, x: Here): Spot => ({ name: say(l.names, x.lang, l.id), at: l.position, size: 4000, id: null, class: 'landing_site' });
/** Without a name it is what was spoken of last, or the middle of a map that is near enough. */
async function spotOf(name: string | null, x: Here, anyhow = false): Promise<Spot | null> {
  if (name !== null) return find(name, x);
  if (onBody.spot) return onBody.spot;
  return anyhow || cameraStore.get().zoom >= 4 ? at(freeCentre(), x, x.w.place.here) : null;
}

/** Down to the place, as near as its size allows, and slowly round it. */
export function shotsTo(s: Pick<Spot, 'at' | 'size'>, radius: number): (from: { center: LngLat; zoom: number }) => Shot[] {
  return (from) => {
    const zoom = zoomOn(s.size, radius);
    const center: LngLat = [s.at[0] + Math.round((from.center[0] - s.at[0]) / 360) * 360, s.at[1]];
    if (zoom < 4) return [{ center, zoom, pitch: 0, bearing: 0, ms: 2800 }, { center, zoom: zoom + 0.2, ms: 4500 }];
    const far = distance(from.center, s.at, radius) > 900_000 && from.zoom > 3;
    return [...(far ? [{ center, zoom: 2.6, pitch: 0, bearing: 0, ms: 2000 }] : []), { center, zoom: zoom - 0.3, pitch: 42, bearing: -20, ms: 3000 }, { center, zoom, pitch: 52, bearing: 20, ms: 7000 }];
  };
}
const flyTo = (s: Pick<Spot, 'at' | 'size'>, x: Here) => x.stage.fly(shotsTo(s, x.now.radius)(x.d.map.camera()));
const placeFor = (s: Spot, x: Here): Place => ({ name: s.name, at: s.at, class: s.class, bounds: null, land: null, zoom: zoomOn(s.size, x.now.radius) });
const spoken = (s: Spot) => (onBody.spot = s);

/** A length as a number that can run up on the screen. */
function long(id: string, label: string, v: number, note?: string): Fact {
  const km = Math.abs(v) >= 10_000;
  return { id, label, value: km ? v / 1000 : v, digits: km ? (Math.abs(v) < 100_000 ? 1 : 0) : 0, unit: km ? t().units.km : t().units.m, note };
}
const mark = (f: BodyFact, x: Here) => (f.confidence ? x.w.confidence[f.confidence] : undefined);

async function sceneOf(s: Spot, x: Here): Promise<Scene> {
  const { w, lang } = x;
  const o = s.id ? await card(s.id, x) : null;
  const f = o?.facts ?? {};
  const list: Fact[] = [];
  const used: BodyFact[] = [];
  const add = (key: string, label: string) => {
    const v = metres(f[key]);
    if (v === null) return;
    list.push(long(key, label, v, mark(f[key]!, x)));
    used.push(f[key]!);
  };
  if (f.diameter_m) add('diameter_m', w.facts.diameter);
  else if (f.size_m) add('size_m', w.facts.size);
  else add('length_m', w.facts.length);
  add('depth_m', w.facts.depth);
  add('height_m', w.facts.height);
  const words = (['age', 'geology'] as const).flatMap((k) => (f[k] && typeof f[k].value !== 'number' ? [(used.push(f[k]), `${w.facts[k]}: ${factTextOf(lang)(f[k])}.`)] : []));
  if (!list.length) {
    const ground = await atPoint(s.at, now(x, (l) => l.group === 'relief' && !l.base), x);
    for (const g of ground) list.push(long('ground', w.facts.ground, g.value));
    return { stop: { key: `${s.at}`, title: s.name, sub: s.class === 'coordinate' ? '' : className(s.class, lang), facts: list, place: placeFor(s, x), say: words.join(' ') || undefined, ...sourced(ground.map((g) => g.layer), x, { limits: ground.length ? w.heightsNote : undefined }) }, shots: shotsTo(s, x.now.radius), facts: async () => list };
  }
  return {
    stop: { key: `${s.at}`, title: s.name, sub: className(s.class, lang), facts: list, place: placeFor(s, x), say: words.join(' ') || undefined, ...signed(used.map((u) => nameOfSource(u.source)), x) },
    shots: shotsTo(s, x.now.radius),
    facts: async () => list,
  };
}

async function places(ask: Extract<BodyAsk, { do: 'place' }>, x: Here): Promise<boolean> {
  const found = await Promise.all(ask.places.map((p) => find(p, x)));
  const there = found.filter((s) => s !== null);
  if (!there.length || (!ask.sure && there.length < found.length)) return ask.sure ? (missing(ask.places[found.indexOf(null)]!, x), true) : false;
  spoken(there.at(-1)!);
  x.stage.dress([]);
  const scenes = await Promise.all(there.map((s) => sceneOf(s, x)));
  await x.stage.show(scenes);
  return true;
}
function missing(said: string, x: Here) {
  const { w, d, stage } = x;
  // The rules read small letters.
  const name = said.replace(/(?:^|\s)\p{L}/gu, (c) => c.toUpperCase());
  d.answer({
    title: w.notFound(name), text: w.notFoundText,
    actions: [{ label: w.onEarth, icon: Search, run: () => stage.travel(null, name) }],
  });
}
const earthly = ({ w, d, stage }: Here) => d.answer({ title: w.earthly[0]!, text: w.earthly[1]!, actions: [{ label: w.toEarth, icon: Globe, run: () => stage.travel(null, d.text) }] });
const noWeather = ({ w, d, now: { id } }: Here) => d.answer({ title: w.air[id]?.[0] ?? w.noLayer, text: w.air[id]?.[1] ?? '' });

async function side(which: Side, x: Here) {
  const { w, d, stage } = x;
  const { width, height } = mapArea();
  const center: LngLat = { near: [0, 0], far: [180, 0], north: [0, 90], south: [0, -90] }[which] as LngLat;
  const all = whole(center, Math.min(width, height));
  onBody.spot = null;
  d.answer({ title: w.sides[which], text: w.sideText[which] });
  await stage.fly([{ ...all, zoom: all.zoom + (which === 'north' || which === 'south' ? 2 : 0), ms: 2600 }]);
}

// ------------------------------------------------------------------- layers --

const now = (x: Here, f: (l: BodyLayer) => boolean) => x.now.info.layers.filter(f);
/** Which of the layers of a group is meant; without a word that says so the first of the usual ones. */
function pick({ group, kinds }: LayerWish, layers: readonly BodyLayer[]): BodyLayer[] {
  const all = layers.filter((l) => l.group === group && !l.base);
  const by = (re: RegExp) => all.filter((l) => re.test(l.id));
  const first = (...lists: BodyLayer[][]) => lists.find((l) => l.length) ?? all.slice(0, 1);
  switch (group) {
    case 'temperature': return kinds.includes('night') ? (kinds.includes('day') ? first(by(/day|night/)) : first(by(/night/))) : first(by(/day/));
    case 'minerals': return kinds.includes('titanium') && !kinds.includes('iron') ? first(by(/titan/)) : first(by(/iron/));
    case 'ice': return kinds.includes('index') ? first(by(/favor/)) : first(by(/sign/));
    case 'light': return kinds.includes('shadow') ? first(by(/shadow/)) : first(by(/sun/));
    default: return all.slice(0, 1);
  }
}
const atPoles = (l: BodyLayer) => typeof l.coverage === 'string' && l.coverage !== 'global' && /lat/.test(l.coverage);
async function layersOn(list: readonly LayerWish[], lasting: boolean, x: Here) {
  const { w, d, stage, lang } = x;
  const layers = [...new Set(list.flatMap((l) => pick(l, x.now.info.layers)))];
  if (!layers.length) return d.answer({ title: w.noLayer, text: '' });
  if (lasting) {
    for (const l of layers) if (!(await putLayer(l.id))) return d.answer({ title: w.tooMany, text: '' });
    stage.lasting();
  } else stage.dress(layers.map((l) => l.id));
  const poles = layers.filter(atPoles);
  const text = unique([...layers.map((l) => say(l.description, lang)), ...layers.map((l) => say(l.caveat, lang)), poles.length ? w.polesOnly : '']).join(' ');
  d.answer({ title: w.layerOn(layers.map((l) => say(l.names, lang, l.id)).join(', ')), text, ...sourced(layers, x) });
  if (!poles.length) return;
  // They cannot be seen from anywhere else.
  const lat = d.map.camera().center[1];
  const south = !/>=/.test(String(poles[0]!.coverage)) || lat < 60;
  if (Math.abs(lat) > 78 && lat < 0 === south) return;
  const { width, height } = mapArea();
  const all = whole([0, south ? -90 : 90], Math.min(width, height));
  await stage.fly([{ ...all, zoom: all.zoom + 2, ms: 2600 }]);
}
function layersOff(list: readonly LayerWish[], x: Here) {
  const { w, d, stage, lang } = x;
  const on = nav.get().bodyLayers;
  const gone = list.flatMap((l) => {
    const mine = now(x, (y) => y.group === l.group && !y.base && y.id in on);
    return l.kinds.length ? mine.filter((y) => pick(l, x.now.info.layers).includes(y)) : mine;
  });
  for (const l of gone) takeLayer(l.id);
  stage.lasting();
  d.answer({ title: gone.length ? w.layerOff(gone.map((l) => say(l.names, lang, l.id)).join(', ')) : w.layersOff, text: '' });
}

// ------------------------------------------------------------------ numbers --

interface Reading {
  layer: BodyLayer;
  value: number;
}
/** What the layers say at a point; those that say nothing there are left out. */
async function atPoint(p: LngLat, layers: readonly BodyLayer[], x: Here): Promise<Reading[]> {
  const readable = layers.filter((l) => l.values);
  if (!readable.length) return [];
  const values = await getValues(x.now.id, [p], readable.map((l) => l.id), x.d.signal);
  return readable.flatMap((layer) => {
    const value = values[layer.id]?.[0];
    return typeof value === 'number' ? [{ layer, value }] : [];
  });
}
const KELVIN = 273.15;
function read({ layer, value }: Reading, x: Here): string {
  const said = readingOf(x.lang)(layer, value);
  return layer.values?.unit === 'K' ? `${said} (${num(x.lang, Math.round(value - KELVIN)).replace(/^-/, '\u2212')}\u00A0°C)` : said;
}

const CARD: Partial<Record<FactKey, readonly (keyof BodyDict['facts'])[]>> = { diameter: ['diameter', 'size', 'length'], depth: ['depth', 'rim', 'floor'], height: ['height'], age: ['age'], composition: ['geology', 'age', 'iron', 'titanium'], area: ['area'], iron: ['iron'], titanium: ['titanium'] };
const FIELD: Partial<Record<keyof BodyDict['facts'], string>> = { diameter: 'diameter_m', size: 'size_m', length: 'length_m', depth: 'depth_m', rim: 'rim_m', floor: 'floor_m', height: 'height_m', area: 'area_m2', age: 'age', geology: 'geology', iron: 'iron_feo', titanium: 'titanium_ti' };
/** What a layer says where the card is silent, or where there is no card. */
const layersFor = (key: FactKey, kinds: LayerWish['kinds'], layers: readonly BodyLayer[]): BodyLayer[] => {
  const of = (group: LayerWish['group'], re = /./) => layers.filter((l) => !l.base && l.group === group && re.test(l.id));
  switch (key) {
    case 'temperature': return kinds.includes('day') === kinds.includes('night') ? of('temperature') : of('temperature', kinds.includes('day') ? /day/ : /night/);
    case 'height': return of('relief');
    case 'composition': case 'age': return of('geology');
    case 'iron': return of('minerals', /iron/);
    case 'titanium': return of('minerals', /titan/);
    case 'gravity': case 'hydrogen': case 'light': case 'ice': return of(key);
    default: return [];
  }
};

async function facts(s: Spot, keys: readonly FactKey[], kinds: LayerWish['kinds'], x: Here) {
  const { w, d, lang } = x;
  const o = s.id ? await card(s.id, x) : null;
  const rows: { name: string; value: string }[] = [];
  const names: string[] = [];
  const used: BodyLayer[] = [];
  const heights = keys.some((k) => ['height', 'depth'].includes(k));
  for (const key of keys) {
    let had = false;
    for (const part of CARD[key] ?? []) {
      const f = o?.facts[FIELD[part]!];
      // The length says it when there is no diameter.
      if (!f || (had && key === 'diameter')) continue;
      had = true;
      const how = [mark(f, x), f.over && (f.over === 'disc' ? w.disc : w.centre)].filter(Boolean).join(', ');
      if (rows.some((r) => r.name === w.facts[part])) continue;
      rows.push({ name: w.facts[part], value: `${factTextOf(lang)(f)}${how && ` · ${how}`}` });
      names.push(nameOfSource(f.source));
    }
    if (had) continue;
    const layers = layersFor(key, kinds, x.now.info.layers);
    for (const r of await atPoint(s.at, layers, x)) {
      rows.push({ name: say(r.layer.names, lang, r.layer.id), value: read(r, x) });
      names.push(nameOfSource(r.layer.source));
      used.push(r.layer);
    }
  }
  spoken(s);
  if (!rows.length) d.answer({ title: w.noFact(keys.map((k) => w.noFactNames[k]).join(', '), s.name), text: keys.some((k) => ['ice', 'light'].includes(k)) ? w.polesOnly : w.noFactText });
  else {
    const one = rows.length === 1 ? rows[0]! : null;
    const text = [keys.includes('temperature') ? w.heatText : '', heights && !keys.includes('temperature') ? w.heightsNote : ''].filter(Boolean).join(' ');
    d.answer({
      title: one ? `${s.name}: ${one.name} — ${one.value.split(' · ')[0]!}` : s.name, text, rows,
      note: w.sources(unique(names).join('; ')),
      how: { ...sourced(used, x).how, sources: unique(names).map((name) => ({ name })) },
    });
  }
  await flyTo(s, x);
}

async function apart(a: Spot, b: Spot, x: Here, before = '') {
  const { w, d, stage, now: { radius }, lang } = x;
  const m = distance(a.at, b.at, radius);
  const amount = makeFormat(lang, t().units).distance(m);
  stage.dress([]);
  const line = between(a.at, b.at, 64);
  // A line that goes over the edge of the map would cross all of it.
  for (let i = 1; i < line.length; i++) line[i] = [line[i]![0] + Math.round((line[i - 1]![0] - line[i]![0]) / 360) * 360, line[i]![1]];
  stage.line(line);
  d.answer({
    title: `${w.distance(a.name, b.name)}: ${amount}`, text: [before, w.distanceText(amount)].filter(Boolean).join(' '),
    rows: [a, b].map((s) => ({ name: s.name, value: placeText(lang)(s.at, 2), place: placeFor(s, x) })),
    how: { sources: [], method: w.distanceHow(makeFormat(lang, t().units).length(radius)) },
  });
  spoken(b);
  await flyTo({ at: line[Math.floor(line.length / 2)]!, size: m * 1.3 }, x);
}

interface Top {
  all: number;
  count: number;
  items: { id: string; class: string; names: Words; position: LngLat; value: number }[];
}
const topOf = (x: Here, by: string, cls: string, least = false, limit = 10) =>
  api<Top>(`/planets/${encodeURIComponent(x.now.id)}/top?${new URLSearchParams({ by, class: cls, least: String(least), limit: String(limit) })}`, { signal: x.d.signal });
const kindName = (cls: string, w: BodyDict) => w.classes[cls] ?? w.classes.other!;
async function rank(ask: Extract<BodyAsk, { do: 'rank' }>, x: Here) {
  const { w, d, stage, lang } = x;
  if (!ask.by) return d.answer({ title: w.rankNone[0]!, text: w.rankNone[1]! });
  const { by } = ask;
  const top = await topOf(x, by, ask.class, ask.least);
  const what = kindName(ask.class, w);
  if (!top.items.length) return d.answer({ title: w.noFact({ diameter_m: w.noFactNames.diameter, depth_m: w.noFactNames.depth, height_m: w.noFactNames.height }[by], what), text: w.noFactText });
  const spots = top.items.map((i): Spot => ({ name: say(i.names, lang, i.id), at: i.position, id: i.id, class: i.class, size: by === 'diameter_m' ? i.value : null }));
  const first = await card(top.items[0]!.id, x);
  const f = first?.facts[by];
  stage.dress([]);
  d.answer({
    title: w.rankTitle(w.rank[by][ask.least ? 1 : 0]!, what), text: w.rankText(num(lang, top.count), num(lang, top.all)),
    rows: top.items.map((i, n) => ({ name: spots[n]!.name, value: amountOf(lang)(i.value, 'm'), place: placeFor(spots[n]!, x) })),
    ...signed([nameOfSource(f?.source)], x, { method: w.rankHow[by] }),
  });
  const best = spots[0]!;
  spoken(best);
  await flyTo({ at: best.at, size: best.size ?? metres(first?.facts.diameter_m) }, x);
}
async function count(cls: string | null, x: Here) {
  const { all } = await topOf(x, 'diameter_m', cls ?? 'crater', false, 1);
  x.d.answer({ title: x.w.count(num(x.lang, all), kindName(cls ?? 'crater', x.w)), text: cls && cls !== 'crater' ? '' : x.w.countText });
}

// ----------------------------------------------------------------- missions --

let kept: { version: string; data: Missions } | null = null;
async function missionsOf(x: Here): Promise<Missions> {
  const { version } = x.now.dataset;
  if (kept?.version !== version) kept = { version, data: await getMissions(x.now.id, x.d.signal) };
  return kept.data;
}
/** A day of a mission is that of the source, not of this time zone. */
function dayOf(ms: number | null, lang: Language): string {
  if (ms === null) return '';
  const iso = new Date(ms).toISOString().slice(0, 10);
  return lang === 'en' ? iso : iso.split('-').reverse().join('.');
}
/** Those that are called so: the craft itself goes before its stages. */
function called<T extends { id: string }>({ stem, number }: MissionName, list: readonly T[]): T[] {
  const id = number === null ? stem : `${stem}-${number}`;
  const exact = list.filter((l) => l.id === id);
  if (exact.length) return exact;
  // "Аполлон" without a number is all of them, without what has fallen after them.
  if (number === null) return list.filter((l) => l.id.startsWith(`${stem}-`) && /^-\d+$|^-[a-z]$/.test(l.id.slice(stem.length)));
  return list.filter((l) => l.id.startsWith(`${id}-`));
}
const sitesOf = (m: MissionName, all: Missions) => called(m, all.landings);

const siteRow = (l: Landing, x: Here) => ({ name: say(l.names, x.lang, l.id), value: [dayOf(l.date, x.lang), say(l.outcome, x.lang)].filter(Boolean).join(' · '), place: placeFor(spotAt(l, x), x) });
const sitesSources = (list: readonly Landing[]) => unique(list.map((l) => nameOfSource(l.source)));
async function mission(m: MissionName, x: Here) {
  const { w, d, stage, lang } = x;
  const all = await missionsOf(x);
  const found = sitesOf(m, all);
  if (!found.length) {
    const lost = called(m, all.unplaced)[0];
    if (lost) return d.answer({ title: w.unplacedTitle(say(lost.names, lang, lost.id)), text: [dayOf(lost.date, lang), say(lost.reason, lang)].filter(Boolean).join('. ') });
    const rovers = called(m, all.untracked);
    if (rovers.length) return noTrack(rovers, x);
    return d.answer({ title: w.noMission, text: w.noMissions[1]! });
  }
  stage.dress([LANDINGS]);
  if (found.length > 1) return listed(found, w.missionsOf(num(lang, found.length)), [], x);
  const l = found[0]!;
  const s = spotAt(l, x);
  spoken(s);
  chooseMission(l.id);
  const rows = ([['operator', l.operator ?? ''], ['date', dayOf(l.date, lang)], ['kind', say(l.kind, lang)], ['outcome', say(l.outcome, lang)], ['at', placeText(lang)(l.position, 4)], ['accuracy', l.accuracy_m === null ? '' : `± ${amountOf(lang)(l.accuracy_m, 'm')}`]] as const)
    .filter(([, value]) => value).map(([key, value]) => ({ name: w.mission[key], value }));
  d.answer({ title: s.name, text: say(l.note, lang), rows, ...signed([nameOfSource(l.source), ...l.facts.map(nameOfSource)], x) });
  await flyTo(s, x);
}
async function listed(list: readonly Landing[], title: string, lost: readonly string[], x: Here) {
  const { w, d, stage, lang } = x;
  const { width, height } = mapArea();
  d.answer({
    title, text: [w.missionsText(num(lang, list.length)), lost.length ? w.unplaced(lost.join(', ')) : ''].filter(Boolean).join(' '),
    rows: list.map((l) => siteRow(l, x)), ...signed(sitesSources(list), x),
  });
  const far = list.filter((l) => Math.abs(l.position[0]) > 90).length > list.length / 2;
  await stage.fly([{ ...whole([far ? 180 : 0, 0], Math.min(width, height)), ms: 2600 }]);
}
/** Of whom the craft without a place are: the source does not say, their names do. */
const LOST: readonly [RegExp, string][] = [[/^luna-\d/, 'USSR'], [/^(?:surveyor|lunar)-/, 'NASA'], [/^(?:hiten|okina)/, 'JAXA'], [/^chandrayaan/, 'ISRO'], [/^change/, 'CNSA']];
async function missions(f: MissionFilter, x: Here) {
  const { w, d, stage, lang } = x;
  const all = await missionsOf(x);
  let list = all.landings.filter((l) => (!f.operators || (l.operator !== null && f.operators.includes(l.operator))) && (!f.crewed || l.rank === 0) && (!f.rovers || l.kind.en === 'Rover') && (!f.year || (l.date !== null && new Date(l.date).getUTCFullYear() === f.year)));
  list = [...list].sort((a, b) => (a.date ?? 0) - (b.date ?? 0));
  if (!list.length) return d.answer({ title: w.noMissions[0]!, text: w.noMissions[1]! });
  stage.dress([LANDINGS]);
  if (f.end) {
    // The first that came down whole, not the first that fell.
    const whole = list.filter((l) => l.rank < 2);
    const l = (whole.length ? whole : list).at(f.end === 'first' ? 0 : -1)!;
    const s = spotAt(l, x);
    spoken(s);
    chooseMission(l.id);
    d.answer({ title: s.name, text: say(l.note, lang), rows: [siteRow(l, x)], ...signed(sitesSources([l]), x) });
    return flyTo(s, x);
  }
  const lost = f.crewed || f.rovers ? [] : all.unplaced.filter((u) => (!f.year || (u.date !== null && new Date(u.date).getUTCFullYear() === f.year)) && (!f.operators || LOST.some(([re, who]) => re.test(u.id) && f.operators!.includes(who))));
  await listed(list, f.crewed ? w.crewed : f.rovers ? w.rovers : f.operators || f.year ? w.missionsOf([f.operators?.join(', '), f.year].filter(Boolean).join(', ')) : w.missions, lost.map((u) => say(u.names, lang, u.id)), x);
}

async function noTrack(list: Missions['untracked'], x: Here) {
  const { w, d, stage, lang } = x;
  const u = list[0]!;
  const s: Spot | null = u.start && { name: say(u.names, lang, u.id), at: u.start, size: 4000, id: null, class: 'landing_site' };
  stage.dress([LANDINGS]);
  d.answer({ title: w.noTrack(list.map((r) => say(r.names, lang, r.id)).join(', ')), text: say(u.reason, lang), rows: list.flatMap((r) => (r.start ? [{ name: `${say(r.names, lang, r.id)}: ${w.start}`, value: placeText(lang)(r.start, 3), place: { ...placeFor({ name: say(r.names, lang, r.id), at: r.start, size: 4000, id: null, class: 'landing_site' }, x) } }] : [])) });
  if (s) spoken(s), await flyTo(s, x);
}
async function tracks(m: MissionName | null, x: Here) {
  const { w, d, stage, now: { radius }, lang } = x;
  const all = await missionsOf(x);
  const amount = (v: number) => makeFormat(lang, t().units).distance(v);
  if (m) {
    const id = m.number === null ? m.stem : `${m.stem}-${m.number}`;
    const own = all.tracks.filter((r) => r.mission === id || (m.number === null && r.mission.startsWith(`${m.stem}-`)));
    if (!own.length) {
      // "Луна-17" brought Lunokhod 1, and it is asked about by both names.
      const lost = called(m, all.untracked);
      if (lost.length) return noTrack(lost, x);
      return d.answer({ title: w.noTracks, text: '' });
    }
    if (own.every((r) => r.mission === own[0]!.mission)) {
      const site = all.landings.find((l) => l.id === own[0]!.mission);
      const points = own.flatMap((r) => r.lines.flat());
      const from = site?.position ?? points[0]!;
      const size = Math.max(600, ...points.map((p) => distance(from, p, radius))) * 2;
      stage.dress([TRACKS, LANDINGS]);
      const s: Spot = { name: site ? say(site.names, lang, site.id) : id, at: from, size, id: null, class: 'landing_site' };
      spoken(s);
      d.answer({
        title: `${w.tracks}: ${s.name}`, text: unique([w.tracksText, ...own.map((r) => say(r.note, lang))]).join(' '),
        rows: own.map((r) => ({ name: [say(r.kind, lang), r.eva === null ? '' : w.eva(r.eva)].filter(Boolean).join(', '), value: r.drawn_m === null ? '' : amount(r.drawn_m) })),
        ...signed(own.map((r) => nameOfSource(r.source)), x, { method: say(own[0]!.method, lang) || undefined }),
      });
      return flyTo(s, x);
    }
  }
  const { width, height } = mapArea();
  const ids = unique(all.tracks.map((r) => r.mission));
  stage.dress([TRACKS, LANDINGS]);
  d.answer({
    title: w.tracks, text: w.tracksText,
    rows: [
      ...ids.map((id) => {
        const site = all.landings.find((l) => l.id === id);
        const own = all.tracks.filter((r) => r.mission === id);
        return { name: site ? say(site.names, lang, id) : id, value: amount(own.reduce((n, r) => n + (r.drawn_m ?? 0), 0)), ...(site && { place: { ...placeFor(spotAt(site, x), x) } }) };
      }),
      ...all.untracked.map((u) => ({ name: say(u.names, lang, u.id), value: x.w.noValue })),
    ],
    ...signed(all.tracks.map((r) => nameOfSource(r.source)), x),
  });
  await stage.fly([{ ...whole([0, 0], Math.min(width, height)), ms: 2600 }]);
}

function orbits(x: Here) {
  const { w, d, stage, now: { sky, radius }, lang } = x;
  const at = momentNow();
  const list = sky?.orbits ?? [];
  if (!list.length) return d.answer({ title: w.noOrbits, text: '' });
  stage.dress(list.map((o) => orbitKey(o.id)));
  d.answer({
    title: w.orbits, text: w.orbitsText,
    rows: list.map((o) => {
      const now = craftAt(o.way, at, radius);
      return {
        name: say(o.names, lang, o.id),
        value: now ? `${amountOf(lang)(now.km, 'km', 0)}${o.tracked !== null && at > o.tracked ? ` · ${w.predicted}` : ''}` : w.ended,
        ...(now && { place: { name: say(o.names, lang, o.id), at: now.position, class: 'place', bounds: null, land: null, zoom: 4 } }),
      };
    }),
    ...signed(list.map((o) => nameOfSource(o.source)), x),
  });
}

// ---------------------------------------------------------------- the light --

const stamp = (ms: number, x: Here) => makeFormat(x.lang, t().units).date(ms, true);
const degrees = (v: number, x: Here) => `${num(x.lang, Math.abs(v), 1)}°`;
/** Says how far the tables reach when they do not reach that moment. */
function noSky(x: Here) {
  const { sky } = x.now;
  const f = makeFormat(x.lang, t().units);
  x.d.answer({ title: sky?.sun ? x.w.noTable(f.date(since(sky.sun)), f.date(until(sky.sun))) : x.w.noTables, text: '' });
}
async function light(s: Spot, when: number | null, clock: boolean, x: Here) {
  const { w, d, now: { sky }, lang } = x;
  const moment = when ?? (clock ? Date.now() : momentNow());
  const { sun } = skyOf(sky, moment);
  if (!sky?.sun || !sun) return noSky(x);
  setMoment(when !== null || !clock ? (when ?? nav.get().time) : null);
  setLight(true);
  const { elevation } = skyAt(s.at, sun);
  const next = sunTimes(sky.sun, s.at, moment);
  const hours = solarTime(s.at[0], sun);
  const time = `${String(Math.floor(hours)).padStart(2, '0')}:${String(Math.floor((hours % 1) * 60)).padStart(2, '0')}`;
  const until0 = next?.ended ? Math.max(0, Math.floor((next.ended - moment) / 86_400_000)) : AHEAD;
  const text = [
    elevation > 0 ? w.sunUp(degrees(elevation, x)) : w.sunDown(degrees(elevation, x)),
    next?.rise ? w.rise(stamp(next.rise, x)) : elevation <= 0 ? w.noRise(num(lang, until0)) : '',
    next?.set ? w.set(stamp(next.set, x)) : elevation > 0 ? w.noSet(num(lang, until0)) : '',
    w.solar(time),
  ].filter(Boolean).join(' ');
  spoken(s);
  d.answer({ title: `${s.name}, ${stamp(moment, x)}: ${elevation > 0 ? w.day : w.night}`, text, note: w.lightHow, how: { sources: sky.source ? [{ name: nameOfSource(sky.source) }] : [], method: w.lightHow, limits: w.clock } });
  // From higher up the edge of the night is seen as well.
  await flyTo({ at: s.at, size: Math.max(s.size ?? 0, 60_000) * 2.5 }, x);
}
function phase(x: Here) {
  const { w, d, now: { sky }, lang } = x;
  const at = momentNow();
  const { sun, earth } = skyOf(sky, at);
  if (!sun || !earth) return noSky(x);
  const p = phaseOf(sun, earth.position);
  d.answer({ title: w.phase(w.phases[phaseName(p)]), text: `${stamp(at, x)}. ${w.lit(num(lang, p.lit * 100))}`, how: { sources: sky?.source ? [{ name: nameOfSource(sky.source) }] : [], limits: w.clock } });
}
const HOUR = 3_600_000;
function when(what: 'full' | 'new', x: Here) {
  const { w, d, now: { sky } } = x;
  const from = Math.max(Date.now(), nav.get().time ?? 0);
  const lit = (at: number) => {
    const { sun, earth } = skyOf(sky, at);
    return sun && earth ? phaseOf(sun, earth.position).lit * (what === 'full' ? 1 : -1) : null;
  };
  let [a, b] = [lit(from), lit(from + HOUR)];
  for (let h = 2; h < 31 * 24 && a !== null && b !== null; h++) {
    const c = lit(from + h * HOUR);
    if (c === null) break;
    if (b > a && b >= c) return d.answer({ title: w[what](stamp(from + (h - 1) * HOUR, x)), text: w.clock, how: { sources: sky?.source ? [{ name: nameOfSource(sky.source) }] : [], method: w.whenHow } });
    [a, b] = [b, c];
  }
  noSky(x);
}

// ------------------------------------------------------------------ flights --

async function flight(s: Spot, round: boolean, x: Here) {
  const { w, d, stage, now: { radius } } = x;
  spoken(s);
  d.answer({ title: w.flight(s.name), text: w.flightText[round ? 1 : 0]! });
  const way = round ? circle(s.at, zoomOn(s.size, radius)) : await flyOver(s.at);
  if (!way) return d.answer({ title: w.noFlight, text: '' });
  await stage.fly(way);
}
async function toEarth(s: Spot, x: Here) {
  const { w, d, lang } = x;
  spoken(s);
  d.answer({ title: w.earth, text: w.earthText(s.name) });
  const seen = await lookAtEarth(s.at);
  if (d.signal.aborted) return;
  if (!seen.ok) {
    const [title, text] = seen.why === 'never_rises' ? w.earthHidden : w.earthNo;
    return d.answer({ title: title!, text: text! });
  }
  // The panel has made room already: only the words change.
  if (seen.moved_m > 0) nano.set({ answer: { title: w.earth, text: `${w.earthText(s.name)} ${w.earthMoved(makeFormat(lang, t().units).distance(seen.moved_m))}` } });
}

// ------------------------------------------------- what the rules do not know --

interface BodyPlan {
  do: 'show' | 'layer' | 'fact' | 'distance' | 'compare' | 'rank' | 'missions' | 'light' | 'flight' | 'earth';
  places: string[];
  topic: LayerWish['group'] | null;
}
const FACT_OF: Partial<Record<LayerWish['group'], FactKey>> = { relief: 'height', geology: 'composition', minerals: 'iron', ice: 'ice', hydrogen: 'hydrogen', temperature: 'temperature', gravity: 'gravity', light: 'light' };
const ALL: MissionFilter = { operators: null, crewed: false, rovers: false, year: null, end: null };
function askOf(p: BodyPlan): BodyAsk | null {
  const place = p.places[0] ?? null;
  switch (p.do) {
    case 'show': return p.places.length ? { do: 'place', places: p.places, sure: false } : null;
    case 'layer': return !p.topic ? null : p.topic === 'imagery' ? { do: 'look', look: 'picture' } : p.topic === 'relief' ? { do: 'look', look: 'relief' } : { do: 'layers', on: true, lasting: false, list: [{ group: p.topic, kinds: [] }], place: undefined };
    case 'fact': return { do: 'fact', facts: p.topic && FACT_OF[p.topic] ? [FACT_OF[p.topic]!] : ['diameter', 'depth', 'height', 'age'], place, kinds: [] };
    case 'distance': return p.places.length > 1 ? { do: 'distance', places: p.places.slice(0, 2) } : null;
    case 'compare': return p.places.length > 1 ? { do: 'compare', places: p.places } : null;
    case 'rank': return { do: 'rank', by: 'diameter_m', class: 'crater', least: false };
    case 'missions': return { do: 'missions', on: true, filter: ALL };
    case 'light': return { do: 'light', place, at: null, now: false };
    case 'flight': return { do: 'flight', place, round: false };
    case 'earth': return { do: 'earth', place };
  }
}
/** The encyclopedia tells where things are on the Earth: here its places mean nothing. */
const onlyWords = (a: Answer): Answer => ({ ...a, rows: a.rows?.map(({ name, value }) => ({ name, value })), more: a.more?.map(onlyWords) });

async function guess(text: string, x: Here) {
  const { d, now: { id }, w } = x;
  const question = isQuestion(text);
  const known = await askKnow(text, d, SELF[id] ?? null);
  if (d.signal.aborted) return;
  if (known && known.sure >= 0.95) return d.answer(onlyWords(tell(known, tongue(text, d.lang)).answer));
  const began = performance.now();
  const plan = await api<{ plan: BodyPlan | null; ms?: number }>('/assistant/plan', { method: 'POST', body: { text: text.slice(0, 300), body: id }, signal: d.signal }).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
  if (d.signal.aborted) return;
  nano.set({ down: !plan, ms: plan?.plan ? (plan.ms ?? performance.now() - began) : null });
  // A name that the words do not have was made up by the model.
  const said = fold(text);
  const honest = plan?.plan && plan.plan.places.every((p) => fold(p).split(/\s+/).some((v) => v.length > 2 && said.includes(v.slice(0, Math.max(3, v.length - 3)))));
  const ask = honest ? askOf(plan.plan!) : null;
  if (ask && (await carry(ask, x))) return;
  if (d.signal.aborted) return;
  nano.set({ ms: null });
  // Without an article the model would answer by heart: here that is not told.
  if (known && known.said.length && known.sure >= 0.3) {
    const told = await answerLast(d, known);
    if (d.signal.aborted) return;
    if (!told.near || known.sure >= 0.5) return d.answer(onlyWords(told.answer));
  }
  if (question) return d.answer({ title: w.unknown, text: w.noFactText });
  nano.set({ phase: 'idle', problem: { say: w.notUnderstood } });
}
