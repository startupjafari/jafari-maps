import type { Bounds, Camera, JafariMap, Language, LngLat, Playback, Shot } from '@jafari/maps';
import { t } from '../../i18n';
import { talkDict } from '../../i18n/nano-talk';
import { className } from '../../i18n/classes';
import { bodiesDict } from '../../i18n/bodies';
import { nanoDict } from '../../i18n/nano';
import { selfDict } from '../../i18n/nano-self';
import { mindDict } from '../../i18n/nano-mind';
import { ApiError, getRoute, isAbort, nearestSettlement, type Route, search } from '../../lib/api';
import type { CatalogLayer } from '../../lib/catalog';
import { bodyOf, can, datasets } from '../../lib/data';
import { boundsOf, haversine, zoomFor } from '../../lib/geo';
import { go, type LayerChoices, type Nav, nav, refine, setLeaving, type Sky, toBody } from '../../lib/nav';
import { settings } from '../../lib/settings';
import { mapArea, mapState } from '../../map/controller';
import { daylight } from '../atmosphere/store';
import { catalogStore, isOn } from '../layers/store';
import { makeFormat } from '../../i18n/quantities';
import type { Happening } from '../command/model';
import { sky } from '../sky/store';
import { chooseTime, isForecast, time } from '../weather/store';
import { answerTo, countryOf, readQuestion } from './answers';
import { readDay } from './ask-day';
import { readHistory } from './ask-history';
import { readMine } from './ask-mine';
import { readSite } from './ask-site';
import { readStory } from './ask-story';
import { readWatch } from './ask-watch';
import { readFilm } from './ask-film';
import { readNear } from './ask-near';
import { readRoad } from './ask-road';
import { readFleet } from './ask-fleet';
import { readRisk } from './ask-risk';
import { readSky } from './ask-sky';
import { readBiz } from './ask-biz';
import { readLand } from './ask-land';
import { readSheet } from './ask-sheet';
import { readDeck } from './ask-deck';
import { readSelf } from './ask-self';
import './called';
import type { BodyStage } from './body-run';
import { readTrip, type Trip, variants } from './body-read';
import { moveShots, WHOLE } from './camera';
import { readDialogue, readTalk } from './dialogue';
import { type Chosen, doubtIn, isChosen } from './doubt';
import { dropFilm, film, isFilming } from './film-store';
import { eventName, type Fact, factsOf, find, happenings, magnitude, nearestHour, type Place, squareAround, weatherAt } from './facts';
import { hourOf, type Light } from './light';
import { twoOf, wanted } from './meant';
import { readOwn } from './own';
import { fold } from './names';
import { type Known, meet, type Plan, readSimply, type Topic, understand } from './plan';
import { asQuestion } from './questions';
import { makeRoom, panelRoom, roomFor } from './room';
import { sampleOf } from './samples';
import { type Ask, cleanText, portable } from './saved';
import { isClosed, mayTell, tellUnread } from './self-desk';
import { nano, onBody, type Problem, prior, START, type State, type Steps, type Stop } from './store';
import { askKnow, carryTold, tell, tongue } from './know';
import { readTell, tellInstead, tellPlan, unslipped } from './tell';
import { turn } from './turn';
import type { Chapter, Doing, Reader, Reel, Turn } from './turns';
import { dropMapSteps, during, type Step } from './undo';
import { hushShow, isSpeaking } from './voice-speak';

/** Layers of a topic, the best first. Those a server does not have or that are empty are left out. */
const LAYERS: Record<Topic, readonly string[]> = {
  quakes: ['usgs-earthquakes'],
  fires: ['firms-viirs-world'],
  volcanoes: ['erupting-volcanoes', 'ncei-volcanoes'],
  storms: ['tropical-cyclones', 'ecmwf-forecast_wind'],
  weather: ['ecmwf-forecast_temperature'],
  temperature: ['ecmwf-forecast_temperature'],
  rain: ['ecmwf-forecast_rain'],
  wind: ['ecmwf-forecast_wind'],
  clouds: ['ecmwf-forecast_clouds'],
  snow: ['gibs-snow-cover'],
  aircraft: [],
  satellites: [],
  launches: ['launch-library', 'gcat-launch-sites'],
  floods: ['glofas-floods', 'gibs-observed-floods'],
  population: ['kontur-population-world'],
  power: ['wri-power-plants'],
  airports: ['ourairports-airports'],
  heritage: ['unesco-world-heritage'],
  glaciers: ['rgi-glaciers-world'],
  air: ['sensor-community-air', 'gibs-aerosol'],
  night: ['gibs-night-lights'],
  cameras: ['public-cameras', 'osm-webcams'],
};
const SKY: Partial<Record<Topic, keyof Sky>> = { aircraft: 'aircraft', satellites: 'satellites' };

/** From here the whole planet is seen, and what turns is the planet. */
const SPACE = WHOLE;
/** Degrees a second while it thinks. */
const TURN = 14;
const MOVING = new Set(['city', 'town', 'village', 'suburb', 'hamlet']);

/** The user has taken the map, or asked for something else. */
class Left extends Error {}

let run: AbortController | null = null;
let playing: Playback | null = null;
/** Turns while it is looked for. */
let turner: Playback | null = null;
/** How often the camera was led to something: a wait on the planet is not one. */
let led = 0;
let skipping = false;
/** What was on the map before the shows. */
let before: { layers: LayerChoices; sky: Sky } | null = null;

/** The same of another body: its layers, the time, the light and the shape. */
type Look = Pick<Nav, 'bodyLayers' | 'time' | 'even' | 'flat'>;
let bodyBefore: Look | null = null;
const lookNow = (): Look => {
  const { bodyLayers, time, even, flat } = nav.get();
  return { bodyLayers, time, even, flat };
};
/** The world that is left is left as it was before the shows. */
const asBefore = (): Partial<Nav> => (mapState.get().world ? (bodyBefore ?? {}) : (before ?? {}));
setLeaving(asBefore);

/** Inside of a request `before` is the last request. */
const before0 = () => before;
const setBefore = (b: NonNullable<typeof before>) => void (before = { layers: b.layers, sky: b.sky });

const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
const wait = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const id = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => (clearTimeout(id), reject(new Left())), { once: true });
  });

/** The short way round the planet. */
export const near = ([lon, lat]: LngLat, from: number): LngLat => [lon + Math.round((from - lon) / 360) * 360, lat];

export function heading([a, b]: LngLat, [c, d]: LngLat): number {
  const r = Math.PI / 180;
  const x = Math.sin((c - a) * r) * Math.cos(d * r);
  const y = Math.cos(b * r) * Math.sin(d * r) - Math.sin(b * r) * Math.cos(d * r) * Math.cos((c - a) * r);
  return ((Math.atan2(x, y) / r) + 360) % 360;
}

const middle = ([w, s, e, n]: Bounds): LngLat => [(w + e) / 2, (s + n) / 2];
/** A film has a picture of its own size, and its words another place. */
let screen: { width: number; height: number; left: number; bottom: number } | null = null;
export const setScreen = (s: typeof screen) => void (screen = s);
const frame = (b: Bounds) => {
  if (screen) return Math.min(11, Math.max(SPACE, zoomFor(b, (screen.width - screen.left) * 0.86, (screen.height - screen.bottom) * 0.84)));
  const a = mapArea();
  const left = panelRoom();
  return Math.min(11, Math.max(SPACE, zoomFor(b[2] < b[0] ? [b[0], b[1], b[2] + 360, b[3]] : b, (a.width - left) * 0.8, a.height * (left ? 0.76 : 0.62))));
};

/** How a place is flown to, and what the camera does there. Every shot is one unbroken movement: the planet turns, comes near, and goes on turning. */
export function shotsOf(p: { at: LngLat; class: string; bounds: Bounds | null; known?: Pick<Known, 'zoom' | 'bearing'> }, from: { center: LngLat; zoom: number }, over: boolean): Shot[] {
  const at = near(p.at, from.center[0]);
  const far = haversine(from.center, p.at) > 1_500_000;
  // Seen from space first, the place faces us before the dive.
  const turn: Shot[] = far ? [{ center: at, zoom: SPACE + 0.5, pitch: 0, bearing: 0, ms: from.zoom < 4 ? 1700 : 2600 }] : [];
  if (p.class === 'country' || p.class === 'region' || over) {
    const zoom = p.bounds ? frame(p.bounds) : p.class === 'country' ? 4 : 7;
    const center = p.bounds && p.class === 'country' ? near(middle(p.bounds), from.center[0]) : at;
    return [...turn, { center, zoom, pitch: 34, bearing: -8, ms: 2800 }, { center, zoom: zoom + 0.25, pitch: 42, bearing: 14, ms: 6500 }];
  }
  if (p.known) return [...turn, { center: at, zoom: p.known.zoom - 0.6, pitch: 62, bearing: p.known.bearing - 50, ms: 3600 }, { center: at, zoom: p.known.zoom, pitch: 70, bearing: p.known.bearing + 40, ms: 8000 }];
  if (p.class === 'peak' || p.class === 'volcano') return [...turn, { center: at, zoom: 11.2, pitch: 62, bearing: -40, ms: 3600 }, { center: at, zoom: 11.9, pitch: 70, bearing: 50, ms: 8000 }];
  if (MOVING.has(p.class)) return [...turn, { center: at, zoom: 12.6, pitch: 48, bearing: -30, ms: 3400 }, { center: at, zoom: 15, pitch: 64, bearing: 40, ms: 8000 }];
  return [...turn, { center: at, zoom: 15.4, pitch: 58, bearing: -30, ms: 3600 }, { center: at, zoom: 16.4, pitch: 66, bearing: 60, ms: 8000 }];
}

const usable = (l: CatalogLayer | undefined): l is CatalogLayer => !!l && !l.closed && l.status !== 'empty' && l.status !== 'unavailable';
export const layersOf = (topic: Topic, all: readonly CatalogLayer[]) => LAYERS[topic].map((id) => all.find((l) => l.id === id)).filter(usable).slice(0, 2);

/** `more`: a step inside of a show, which Back does not stop at. */
function dress(topic: Topic | null, more = false): boolean {
  dayAgain();
  mapState.get().map?.setOverlay(ROUTE, null);
  before ??= { layers: nav.get().layers, sky: nav.get().sky };
  const catalog = catalogStore.get().catalog?.layers ?? [];
  // The parts of the map itself that the user has hidden stay hidden.
  const layers: LayerChoices = Object.fromEntries(Object.entries(before.layers).filter(([, c]) => c === false));
  const list = topic ? layersOf(topic, catalog) : [];
  const flying = topic && SKY[topic];
  (more ? refine : go)({ panel: null, object: null, thing: null, here: null, flyer: null, events: false, hexes: null, layers: { ...layers, ...Object.fromEntries(list.map((l) => [l.id, true])) }, sky: { satellites: false, aircraft: false, ships: false, ...(flying && { [flying]: true }) } });
  return !topic || list.length > 0 || !!flying;
}

/** Shows one stop; `false`: the user went on to the next one. */
async function play(p: Playback, signal: AbortSignal): Promise<boolean> {
  if (signal.aborted) throw new Left();
  // The planet that turned while it was being looked for.
  if (playing !== p) playing?.stop();
  skipping = false;
  playing = p;
  led++;
  nano.set({ paused: false });
  const how = await p.done;
  if (playing === p) playing = null;
  if (signal.aborted) throw new Left();
  if (how === 'stopped' && !skipping) throw new Left();
  return !skipping;
}

/** The planet turns until there is something to show. */
async function orbit(map: JafariMap, signal: AbortSignal) {
  if (still()) return;
  const c = map.camera();
  const { width, height } = mapArea();
  // On a phone from farther away: the whole planet with the ways round it is to be seen.
  const zoom = Math.min(SPACE, Math.log2(Math.min(width, height * 0.95) / 198));
  playing = turner = map.play([{ zoom, pitch: 0, bearing: 0, center: near([c.center[0] + 25, Math.max(-30, Math.min(30, c.center[1]))], c.center[0]), ms: 1500 }]);
  const how = await playing.done;
  // It may have been found while the camera was on its way.
  if (how === 'finished' && !signal.aborted && (['thinking', 'looking'].includes(nano.get().phase) || film.get().step === 'preparing')) playing = turner = turn(map, TURN);
}
/** The same while a film is prepared; ends when what comes back is called. */
export function waitOnPlanet(map: JafariMap, signal: AbortSignal): () => void {
  lift(map, 'line');
  const end = () => {
    if (playing === turner) playing = null;
    turner?.stop();
    turner = null;
  };
  signal.addEventListener('abort', end, { once: true });
  void orbit(map, signal);
  return end;
}

const subtitle = (p: Place, lang: Language) => p.sub ?? (p.land || p.class === 'country' ? '' : className(p.class, lang));

/** The Sun and the forecast go by the clock again. */
function dayAgain() {
  if (!daylight.get().at) return;
  daylight.set({ at: null });
  time.set({ at: null });
}

/** Other values for the numbers that stand there; what was not said is not added. */
const exchange = (place: Place, facts: readonly Fact[]) =>
  nano.set({ stops: nano.get().stops.map((s) => (s.place === place ? { ...s, facts: s.facts.map((x) => facts.find((y) => y.id === x.id) ?? x) } : s)) });

/** Places with numbers of their own; those of a country are not of an hour, and those of a file of the user are the user's. */
const toldOf = () => nano.get().stops.flatMap(({ place }) => (place && !place.land && !place.facts ? [place] : []));

/** The Sun goes on to the next night, day, or edge of it at a place; the forecast and its numbers go with it. */
async function lightAt(map: JafariMap, light: Light, place: Place | null, lang: Language, signal: AbortSignal, view: Camera | null = null) {
  const at = hourOf(light, place?.at ?? map.camera().center);
  const forecasts = (catalogStore.get().catalog?.layers ?? []).filter((l) => isForecast(l) && isOn(l, nav.get().layers));
  const hour = nearestHour(forecasts[0]?.raster?.times ?? [], at.getTime());
  if (hour) chooseTime(hour.at);
  // Places beside each other are told of at the same hour.
  for (const p of toldOf()) {
    // Within a day the hour says enough.
    const clock = new Intl.DateTimeFormat(lang, { hour: '2-digit', minute: '2-digit', hour12: false });
    void weatherAt(p.at, at.getTime(), lang, (h) => talkDict[lang].at(clock.format(h)), signal).then((facts) => {
      if (signal.aborted || !facts.length) return;
      exchange(p, facts);
    }, () => {});
  }
  const moves = !forecasts.length && !still();
  if (moves && map.atmosphere().sun === 'now') map.setAtmosphere({ sun: new Date() });
  try {
    if (moves) await play(map.play([{ ...view, sun: at, ms: 2600 }]), signal);
  } finally {
    if (!signal.aborted) daylight.set({ at });
  }
}

export interface Scene {
  stop: Stop;
  shots(from: { center: LngLat; zoom: number }): Shot[];
  /** Asked again when a show that was left goes on. */
  facts(signal: AbortSignal): Promise<Fact[]>;
  /** Then the planet turns for so long, ms. */
  turns?: number;
  /** Layers of this scene, where a show has several; otherwise they stay as they are. */
  topic?: Topic | null;
}

function sceneOf(p: Place, topic: Topic | null, lang: Language, known?: Known): Scene {
  const over = !!topic;
  const facts = (signal: AbortSignal) => topic && (p.bounds || !p.land) ? happenings(topic, p.bounds, lang, signal).then((h) => (h.facts.length ? h.facts : factsOf(p, lang, signal))) : factsOf(p, lang, signal);
  return {
    stop: { key: `${p.at}`, title: p.name, sub: topic ? nanoDict[lang].topics[topic] : subtitle(p, lang), facts: [], place: p },
    shots: (from) => shotsOf({ ...p, known }, from, over),
    facts: (signal) => facts(signal).catch(() => []),
  };
}

/** A chapter of a story: its words and numbers are there before it begins. */
function sceneOfChapter(c: Chapter, i: number): Scene {
  const { place } = c;
  return {
    stop: { key: `chapter ${i}`, title: c.title, sub: c.sub, facts: c.facts, place, say: c.say, note: c.note },
    topic: c.topic,
    facts: async () => c.facts,
    shots(from) {
      if (c.far || !place) {
        const center = place ? near(place.bounds ? middle(place.bounds) : place.at, from.center[0]) : near([from.center[0] + 30, 18], from.center[0]);
        return [{ center, zoom: SPACE + (place ? 0.8 : 0), pitch: 0, bearing: 0, ms: 3000 }, { zoom: SPACE + (place ? 1 : 0.2), ms: 5500 }];
      }
      return shotsOf({ ...place, known: c.look }, from, place.class === 'region');
    },
    // The data of a theme are all round the planet.
    turns: !place && !c.far ? 8000 : undefined,
  };
}

/** One of the greatest events: down to where it was. Sources name places in English; the nearest town of the map has its name in every language. */
async function sceneOfEvent(e: Happening, topic: Topic, lang: Language, signal: AbortSignal): Promise<Scene> {
  const dataset = datasets.get().current;
  const town = e.names[lang] && lang !== 'en' || !dataset || topic === 'storms' || topic === 'volcanoes' ? null : await Promise.race([nearestSettlement(e.position, lang, dataset.id, signal).catch(() => null), wait(2500, signal).then(() => null)]);
  const from = town?.name && town.distance! < 1_500_000 ? nanoDict[lang].from(makeFormat(lang, t().units).distance(town.distance!), town.name) : eventName(e, lang);
  const f = makeFormat(lang, t().units);
  const at = e.position;
  return {
    stop: { key: e.id, title: [magnitude(e, lang), from].filter(Boolean).join(' · ') || nanoDict[lang].topics[topic], sub: `${nanoDict[lang].topics[topic]} · ${f.date(e.at, true)}`, facts: [], place: { name: [magnitude(e, lang), from].filter(Boolean).join(', ') || nanoDict[lang].topics[topic], at, class: 'event', bounds: null, land: null } },
    shots(camera) {
      const c = near(at, camera.center[0]);
      const far = haversine(camera.center, at) > 3_000_000;
      return [...(far ? [{ center: c, zoom: 2.4, pitch: 0, bearing: 0, ms: 2000 }] : []), { center: c, zoom: topic === 'storms' ? 4.6 : 6.4, pitch: 44, bearing: -20, ms: 2800 }, { center: c, zoom: topic === 'storms' ? 5 : 7.2, pitch: 54, bearing: 25, ms: 5500 }];
    },
    facts: async () => [],
  };
}

/** How many fly there now; they are being fetched as the show begins. */
async function satellitesNow(lang: Language, signal: AbortSignal): Promise<Fact[]> {
  for (let i = 0; i < 32 && !sky.get().satellites; i++) await wait(250, signal);
  const n = sky.get().satellites?.all.length;
  return n ? [{ id: 'satellites', label: nanoDict[lang].facts.satellites, value: n, digits: 0, unit: '' }] : [];
}

/** The whole planet with a topic on it. */
function sceneOfWorld(topic: Topic, facts: (signal: AbortSignal) => Promise<Fact[]>, lang: Language): Scene {
  const d = nanoDict[lang];
  return {
    stop: { key: 'world', title: d.topics[topic], sub: d.world, facts: [], place: null },
    shots: (from) => [{ center: near([from.center[0] + 30, 18], from.center[0]), zoom: SPACE, pitch: 0, bearing: 0, ms: 1800 }],
    // Two thirds of the planet pass by with the data on it.
    turns: 13_000,
    facts: (signal) => facts(signal).catch(() => []),
  };
}

/** Along a way: over it as a whole, then low above the road, and up again. */
function sceneOfRoute(r: Route, ends: readonly Place[], lang: Language): Scene {
  const d = nanoDict[lang].facts;
  const f = makeFormat(lang, t().units);
  const line = r.geometry;
  const box = boundsOf(line) ?? r.bbox;
  const N = 7;
  const at = (k: number) => line[Math.min(line.length - 1, Math.round(k * (line.length - 1)))]!;
  const low = Math.min(11.5, Math.max(8, 15 - Math.log2(Math.max(1, r.distance / 1000))));
  const points = Array.from({ length: N + 1 }, (_, i) => at(i / N));
  const facts: Fact[] = [
    { id: 'distance', label: d.distance, value: r.distance / 1000, digits: 0, unit: t().units.km },
    { id: 'duration', label: d.duration, value: r.duration / 3600, digits: 1, unit: t().units.h, note: f.duration(r.duration) },
    ...(r.elevation ? [{ id: 'ascent', label: d.ascent, value: r.elevation.ascent, digits: 0, unit: t().units.m }] : []),
  ];
  return {
    stop: { key: 'route', title: ends.map((p) => p.name).join(' → '), sub: t().modes.route, facts: [], place: null },
    shots: (from) => {
      const lon = from.center[0];
      const whole: Shot = { center: near(middle(box), lon), zoom: frame(box), pitch: 20, bearing: 0, ms: 2600 };
      let turn = heading(points[0]!, points[1]!);
      return [
        whole,
        ...points.map((p, i): Shot => {
          const next = heading(points[Math.max(0, i - 1)]!, points[Math.min(N, i + 1)]!);
          turn += ((next - turn + 540) % 360) - 180;
          return { center: near(p, lon), zoom: low, pitch: 58, bearing: turn, ms: i ? 2100 : 2600 };
        }),
        { ...whole, pitch: 0, ms: 2600 },
      ];
    },
    facts: async () => facts,
  };
}

/** What is shown stands clear of the words, or of the line alone; `null`: the map is whole again. */
export function lift(map: JafariMap, beside: 'words' | 'line' | null) {
  const on = beside !== null;
  const { width, height } = mapArea();
  const middle = map.unproject([width / 2, height / 2]);
  makeRoom(map, on ? roomFor(beside) : {}, on && !still() ? 900 : 0);
  // The colours of steepness are for planning a way; here they would hide the mountains.
  if (!mapState.get().world && datasets.get().current?.terrain) map.setRelief({ slopes: !on });
  // Without the words the map stays where it is.
  if (!on && middle.every(Number.isFinite)) map.jumpTo({ center: middle });
}

/** A phrase that has begun is said to its end, and meanwhile the camera goes on round the place. */
async function untilSaid(map: JafariMap, signal: AbortSignal) {
  while (isSpeaking() && !signal.aborted) {
    const { bearing, zoom } = map.camera();
    const p = map.play(still() || zoom < 3 ? [{ hold: 30_000 }] : [{ bearing: bearing + 40, ms: 20_000 }]);
    const timer = setInterval(() => {
      if (isSpeaking() || nano.get().paused) return;
      skipping = true;
      p.stop();
    }, 100);
    try {
      if (!(await play(p, signal))) return;
    } finally {
      clearInterval(timer);
    }
  }
}

/** Where the camera will be in the next scene: its tiles come while this one is being looked at. From afar as well, for the dive. */
export function aheadOf(shots: readonly Shot[]): Partial<Camera>[] {
  const all: Partial<Camera>[] = [];
  let c: Partial<Camera> = {};
  for (const s of shots) all.push((c = { ...c, ...Object.fromEntries((['center', 'zoom', 'bearing', 'pitch'] as const).flatMap((k) => (s[k] === undefined ? [] : [[k, s[k]]]))) }));
  const arrival = all[Math.max(0, all.length - 2)]!;
  const steps = [3, 6, 9].flatMap((d) => ((arrival.zoom ?? 0) - d > SPACE ? [{ ...arrival, zoom: arrival.zoom! - d, pitch: 0 }] : []));
  return [arrival, all.at(-1)!, ...steps, ...all.slice(0, -2)].slice(0, 12);
}

/** The scenes of the last show: "the next one" goes on with them. */
let played: { scenes: Scene[]; versus: boolean } | null = null;

async function perform(map: JafariMap, scenes: Scene[], signal: AbortSignal, versus = false, first = 0, end = scenes.length) {
  played = { scenes, versus };
  nano.set({ phase: 'show', stops: scenes.map((s) => s.stop), index: first, there: false, versus });
  lift(map, 'words');
  scenes.forEach((s, i) =>
    s.facts(signal).then((facts) => {
      const { stops } = nano.get();
      if (!signal.aborted && stops[i]?.key === s.stop.key) nano.set({ stops: stops.map((x, n) => (n === i ? { ...x, facts } : x)) });
    }),
  );
  for (const [i, s] of scenes.entries()) {
    if (i < first || i >= end) continue;
    nano.set({ index: i, there: false });
    if (s.topic !== undefined && i > first) dress(s.topic, true);
    const c = map.camera();
    const shots = s.shots(c);
    const arrive = s.stop.key === 'route' ? 0 : Math.max(0, shots.length - 2);
    const led = map.play(shots, { onShot: (n) => n >= arrive && nano.set({ there: true }) });
    const next = i + 1 < end ? scenes[i + 1] : undefined;
    const last = shots.at(-1)!;
    if (next && !still()) map.prepare(aheadOf(next.shots({ center: last.center ?? c.center, zoom: last.zoom ?? c.zoom })));
    let on = await play(led, signal);
    nano.set({ there: true });
    if (on && s.turns && !still()) on = await play(turn(map, TURN, s.turns), signal);
    if (on) await untilSaid(map, signal);
  }
}

/** Layers of a scene while it is filmed. */
export const dressScene = (topic: Topic | null) => dress(topic, true);
/** The last show with the numbers that came with it; `null`: there is nothing to film. */
export function reel(): Reel | null {
  const { stops, answer } = nano.get();
  if (answer) return answer.reel?.() ?? null;
  if (!played || !stops.length) return null;
  const { scenes } = played;
  const names = stops.map((s) => s.title);
  const told = scenes.some((s) => s.stop.say);
  return {
    title: scenes.length === 1 || told || scenes[0]!.stop.key === 'world' ? names[0]! : names.length > 4 ? `${names.slice(0, 3).join(' · ')} …` : names.join(' · '),
    sub: scenes.length === 1 || told ? stops[0]!.sub : '',
    scenes: scenes.map((s, i) => ({ ...s, stop: stops[i] ?? s.stop })),
  };
}

const fail = (problem: Problem) => nano.set({ phase: 'idle', problem, stops: [] });

/** The first that knows the request takes it. */
/** In the order in which they are asked; exported for the test of their time. */
export const READERS: readonly Reader[] = [readFilm, readSelf, readDeck, readWatch, readFleet, readRisk, readDay, readRoad, readSheet, readBiz, readMine, readOwn, readSite, readLand, readSky, readNear, readStory, readHistory];
/** What these find out is about the user: it is not passed on. */
const OWN: ReadonlySet<Reader> = new Set([readWatch, readMine, readOwn, readFleet, readSheet, readBiz, readSelf]);
/** These come after a doubt is cleared, and read what is meant instead of what was said. */
const LATER: readonly Reader[] = [readDialogue, readQuestion];
/** The last request that was shown; forgotten when Nano is closed. */
let last: Turn | null = null;
const ROUTE = 'nano-route';
let asked: Parameters<typeof show> | null = null;
/** The camera is led although nothing is being told. */
export const isMoving = () => playing !== null;
/** The same once more, without asking what was meant. */
export const again = () => asked && void show(...asked);

/** A plan with places that need no search and the time of day to see them at. */
type Asked = Plan & { known?: readonly (Place | undefined)[]; light?: Light };

const wayOf = (coordinates: LngLat[]) => ({ type: 'line' as const, coordinates, color: '#6ca8ff', width: 7, order: 21, outline: { color: '#0b1730', width: 2 } });
/** The way grows from its beginning to its end while the camera looks at the whole of it. */
async function drawn(map: JafariMap, line: LngLat[], signal: AbortSignal) {
  const STEPS = 26;
  try {
    for (let i = 1; i < STEPS && !still() && line.length > 3; i++) {
      const k = i / STEPS;
      map.setOverlay(ROUTE, wayOf(line.slice(0, Math.max(2, Math.ceil(line.length * k * k * (3 - 2 * k))))));
      await wait(80, signal);
    }
  } catch {
    // Stopped while it was growing: the way is whole all the same. For another request it is gone.
    const { phase, stops } = nano.get();
    if (phase !== 'done' || stops[0]?.key !== 'route') return;
  }
  map.setOverlay(ROUTE, wayOf(line));
}

/** The planet comes nearer and turns slowly before the first request. Who looks at a place keeps it. */
let greeting: Playback | null = null;
export function greet() {
  const { map } = mapState.get();
  if (!map || still() || nano.get().phase !== 'idle' || map.camera().zoom >= 3) return;
  lift(map, 'line');
  // A small body is whole on the screen already, and its light is that of a real moment: it stands.
  if (mapState.get().world) return;
  const c = map.camera();
  const { width, height } = mapArea();
  const mine = (greeting = map.play([{ zoom: Math.min(SPACE, Math.log2(Math.min(width, height * 0.8) / 198)), pitch: 0, bearing: 0, center: near([c.center[0] + 18, Math.max(-25, Math.min(25, c.center[1]))], c.center[0]), ms: 1900 }]));
  let frames = 0;
  const began = performance.now();
  const count = () => {
    if (greeting !== mine) return;
    frames++;
    requestAnimationFrame(count);
  };
  requestAnimationFrame(count);
  // For a minute: a tablet that was left with it does not turn all night. A device that could not keep up with the approach is left in peace, so that writing stays quick.
  void mine.done.then((how) => {
    if (how !== 'finished' || greeting !== mine) return;
    const slow = frames / ((performance.now() - began) / 1000) < 28;
    nano.set({ calm: slow });
    greeting = slow ? null : turn(map, 3, 60_000);
  });
}
const greeted = () => {
  greeting?.stop();
  greeting = null;
};

// -------------------------------------------------------- to another world --

/** Where a request leads and what is asked for there: it goes on when the map has come. */
let trip: Pick<Trip, 'to' | 'then'> | null = null;
let world = mapState.get().world;
const hasMoon = () => datasets.get().bodies.some((d) => bodyOf(d) === 'moon');
function depart(to: string | null, then: string) {
  const lang = settings.get().language;
  leaveShow();
  trip = { to, then };
  nano.set({ ...START, open: true, calm: nano.get().calm, down: nano.get().down, text: then, phase: 'looking', got: [bodiesDict[lang].names[to ?? 'earth'] ?? ''] });
  toBody(to, { panel: null });
}
/** What was shown and said belongs to the world that is gone. */
function watchWorlds() {
  const now = mapState.get();
  // The camera belongs to the passage.
  if (now.going && run) leaveShow();
  if (now.world !== world) {
    world = now.world;
    const then = trip?.to === world ? trip.then : '';
    trip = null;
    before = bodyBefore = last = played = null;
    asked = null;
    onBody.spot = null;
    const { open, calm, down, draft } = nano.get();
    leaveShow();
    dropMapSteps();
    nano.set({ ...START, open, calm, down, draft });
    // After the parts of the new map have come.
    if (open && now.map) setTimeout(() => (then ? void show(then) : lift(now.map!, 'line')), 60);
  } else if (trip && !now.going && nav.get().body !== trip.to) {
    // Called back on the way, or that map could not be made.
    trip = null;
    nano.set({ phase: 'idle', problem: { say: bodiesDict[settings.get().language].failed } });
  }
}
mapState.subscribe(watchWorlds);
nav.subscribe(watchWorlds);

/** "Покажи кратер Тихо" on the Earth: is it there and not here? The Earth has craters of its own. */
async function isThere(name: string, lang: Language, signal: AbortSignal): Promise<boolean> {
  const moon = datasets.get().bodies.find((d) => bodyOf(d) === 'moon');
  const here = datasets.get().current;
  if (!moon || !can(moon, 'search')) return false;
  const forms = variants(name);
  const said = (h: { name: string }) => forms.some((f) => fold(f) === fold(h.name));
  const ask = (dataset: string) => Promise.all(forms.slice(0, 4).map((q) => search({ q, lang, dataset, limit: 3 }, signal).catch((e) => (isAbort(e) ? Promise.reject(e) : [])))).then((all) => all.flat());
  const [up, down] = await Promise.all([ask(moon.id), here && can(here, 'search') ? ask(here.id) : []]);
  return up.some((h) => said(h) || h.score >= 0.9) && !down.some((h) => /crater|volcano|peak/.test(h.class) && said(h));
}

/** From the words to the end of the show. `ready`: a plan or places that need no thinking. */
/** `ask`: how it is kept, when that is known. `chosen`: what a name in it means, when that was asked. */
/** `steps`: this is one of several orders of a request. */
export async function show(text: string, ready?: Asked | { names: string; list: readonly Known[] }, ask?: Ask, chosen?: Chosen, steps: Steps | null = null) {
  const { map, world: here, going } = mapState.get();
  if (!map) return;
  // On the way nothing can be shown: it is asked again there.
  if (going || trip) {
    if (trip) trip.then = text;
    return;
  }
  leaveShow();
  dropFilm();
  const previous = asked;
  // Words of an example mean the same wherever they come from.
  if (here) ready = chosen = undefined;
  else ready ??= sampleOf(text);
  ask ??= { text, ...(here && { body: here }), ...(ready && 'do' in ready && !sampleOf(text) && { plan: portable(ready) }) };
  const picture = pictureOf(map, previous);
  asked = [text, ready, ask, chosen];
  turner = null;
  const said = nano.get();
  prior.state = said;
  if (!ready && !here) text = unslipped(text);
  const over = during(text);
  // What came from a file of the user is not passed on.
  const before = last && { ...last, stops: said.stops.filter((s) => !s.place?.facts), answer: said.answer?.own ? null : said.answer };
  const mine = new AbortController();
  run = mine;
  const { signal } = mine;
  const lang = settings.get().language;
  nano.set({ ...START, open: true, calm: nano.get().calm, down: nano.get().down, text, ask, steps, phase: 'thinking' });
  document.documentElement.toggleAttribute('data-show', true);
  /** The rest is offered when the first thing is done. */
  const two = ready || here ? null : twoOf(wanted(text));
  const meant = ready ? text : (two?.first ?? wanted(text));
  const picked = (name: string) => (chosen?.place && isChosen(name, chosen) ? chosen.place : undefined);
  let turning: Promise<void> = Promise.resolve();
  /** Where the camera was before it went up to the planet to wait. */
  let left: Camera | null = null;
  let hurry = () => {};
  /** From a plan to the end of its show. */
  const carry = async (plan: Plan, known: readonly (Place | undefined)[] = [], light?: Light) => {
    const { topic } = plan;
    nano.set({ got: [...new Set([...plan.places, ...(topic ? [nanoDict[lang].topics[topic]] : [])])] });
    const shown = wait(still() || known.length ? 0 : 520, signal);
    const found = await Promise.all(plan.places.map((p, i) => known[i] ?? picked(p) ?? find(p, lang, topic, signal).catch((e) => (isAbort(e) ? Promise.reject(e) : null))));
    // What was understood is seen for a moment, while it is being found.
    await shown;
    if (signal.aborted) return;
    const places = found.filter((p) => p !== null);
    // What was added to the last request is what it is about: without it there is nothing new to show.
    const lost = plan.places.filter((_, i) => !found[i]);
    if (lost.length && (!places.length || known.length)) return fail({ missing: lost.join(', ') });
    // The server refuses it anyway; here it is only said in words.
    if (plan.do === 'route' && isClosed('routes')) return fail(shut());
    if (!dress(topic) && topic) return fail('noLayer');
    last = { text, plan, places, stops: [], answer: null };

    if (plan.do === 'report') {
      const { reportAbout } = await import('../report/make');
      playing?.stop();
      await turning;
      const c = map.camera();
      await reportAbout(places[0] ?? { name: '', at: c.center, class: 'place', bounds: null, land: null }, signal);
      return;
    }
    if (plan.do === 'route' && places.length > 1) {
      const dataset = datasets.get().current!;
      let late = false;
      const r = await getRoute({ profile: 'car', points: places.map((p) => p.at), alternatives: 0, lang, avoid: [] }, dataset.id, signal).catch((e) => {
        if (isAbort(e)) throw e;
        late = !(e instanceof ApiError) || e.status >= 500 || e.status === 429;
        return null;
      });
      if (signal.aborted) return;
      // Not ready in time is not "there are no roads".
      if (late) {
        const { busy } = (await import('../../i18n/nano-road')).roadDict[lang];
        return fail({ say: `${busy.title}. ${busy.text}` });
      }
      if (!r?.routes[0]) return fail('noRoute');
      void drawn(map, r.routes[0].geometry, signal);
      await perform(map, [sceneOfRoute(r.routes[0], places, lang)], signal);
      return nano.set({ phase: 'done' });
    }
    let scenes: Scene[];
    if (topic && !places.length) {
      const all = happenings(topic, null, lang, signal);
      const { top } = await Promise.race([all, wait(4000, signal).then(() => ({ top: [] as Happening[] }))]);
      scenes = [sceneOfWorld(topic, (s) => (topic === 'satellites' ? satellitesNow(lang, s) : happenings(topic, null, lang, s).then((h) => h.facts)), lang), ...(await Promise.all(apart(top, 3).map((e) => sceneOfEvent(e, topic, lang, signal))))];
    } else {
      scenes = places.map((p) => sceneOf(p, topic, lang));
      const only = places.length === 1 ? places[0]! : null;
      if (topic && only?.bounds) {
        const { top } = await Promise.race([happenings(topic, only.bounds, lang, signal), wait(3000, signal).then(() => ({ top: [] as Happening[] }))]);
        scenes.push(...(await Promise.all(apart(top, 1).map((e) => sceneOfEvent(e, topic, lang, signal)))));
      }
    }
    if (signal.aborted) return;
    await perform(map, scenes, signal, plan.do === 'compare' && places.length > 1);
    if (light) await lightAt(map, light, places.at(-1) ?? null, lang, signal);
    nano.set({ phase: 'done' });
  };
  try {
    go({ panel: null });
    if (ready && 'list' in ready) {
      dress(null);
      const places = ready.list.map((k): [Place, Known] => [{ name: k.names[lang], at: k.at, class: k.height ? 'peak' : 'place', bounds: null, land: null, height: k.height }, k]);
      const scenes = places.map(([p, k]) => sceneOf(p, null, lang, k));
      scenes.forEach((s) => (s.stop.sub = ready.names));
      last = { text, plan: { do: 'tour', places: places.map(([p]) => p.name), topic: null }, places: places.map(([p]) => p), stops: [], answer: null };
      await perform(map, scenes, signal);
      return nano.set({ phase: 'done' });
    }
    const doing: Doing = {
      map, text, lang, signal, last: before, chosen,
      async tour(places, topic, versus = false) {
        dress(topic);
        // What came from a file of the user is not gone on from: it would be passed on.
        last = places.some((x) => x.facts) ? null : { text, plan: { do: versus ? 'compare' : places.length > 1 ? 'tour' : topic ? 'show' : 'fly', places: places.map((x) => x.name), topic }, places, stops: [], answer: null };
        await perform(map, places.map((x) => sceneOf(x, topic, lang)), signal, versus);
      },
      run(plan, known, light) {
        // "And in Rome?" says nothing without what was before it.
        const alone = readTalk(text, null);
        const whole = alone?.do === 'plan' && alone.plan.places.length === plan.places.length;
        ask = { text, ...(!whole && { plan: portable({ ...plan, light }) }) };
        nano.set({ ask });
        asked = [text, { ...plan, known, light }, ask];
        return carry(plan, known, light);
      },
      async stage(place) {
        // It is known: the waiting is over, and nothing leads back to where the camera was.
        left = null;
        dress(null);
        nano.set({ phase: 'show' });
        lift(map, 'words');
        last = place && { text, plan: { do: 'fly', places: [place.name], topic: null }, places: [place], stops: [], answer: null };
        const c = map.camera();
        await play(map.play(place ? shotsOf({ ...place, bounds: place.bounds ?? squareAround(place.at, 600) }, c, true).slice(0, -1) : [{ zoom: SPACE, pitch: 0, bearing: 0, center: near([c.center[0], 12], c.center[0]), ms: 1500 }]), signal);
      },
      keep: () => keep(),
      fail: () => fail('noLayer'),
      async story(load) {
        // The planet turns until everything is known: a story is not begun without its end.
        const chapters = await load;
        if (signal.aborted) return;
        if (!chapters.length) return fail('noLayer');
        dress(chapters[0]!.topic ?? null);
        const places = chapters.flatMap((c) => (c.place && c.place.class !== 'event' ? [c.place] : []));
        const about = chapters[0]!.place;
        last = about ? { text, plan: { do: 'fly', places: [about.name], topic: null }, places: [about], stops: [], answer: null } : places.length ? { text, plan: { do: 'tour', places: places.slice(0, 6).map((p) => p.name), topic: null }, places: places.slice(0, 6), stops: [], answer: null } : null;
        await perform(map, chapters.map(sceneOfChapter), signal);
      },
      answer: (answer) => {
        if (signal.aborted) return;
        lift(map, 'words');
        nano.set({ answer });
        // An answer with a place of its own flies there from here.
        back();
      },
      async move(moves, far) {
        const at = left ?? map.camera();
        keep();
        const { width, height } = mapArea();
        const shots = moveShots(at, moves, far, width, height, still());
        if (shots) return void (await play(map.play(shots), signal));
        if (moves.some((m) => m.to === 'closer')) return doing.say('nearest');
        if (moves.some((m) => m.to === 'farther' || m.to === 'world')) doing.say('farthest');
      },
      async light(light) {
        const at = left;
        keep();
        const { index, stops } = said;
        const place = stops[Math.min(index, stops.length - 1)]?.place ?? last?.places.at(-1) ?? null;
        if (light) return lightAt(map, light, place, lang, signal, at);
        dayAgain();
        // The numbers of this hour come back as well.
        await Promise.all(toldOf().map(async (p) => {
          const facts = await factsOf(p, lang, signal);
          if (!signal.aborted) exchange(p, facts);
        }));
      },
      steps(list) {
        void show(list[0]!, undefined, undefined, undefined, { list, at: 0, bad: [] });
      },
      lasting(change) {
        const now = nav.get();
        refine(change(now));
        if (before0()) setBefore(change(before0()!));
      },
      async again() {
        if (previous) void show(...previous);
        else doing.say('nothing');
      },
      async go(to) {
        asked = previous;
        if (!played) return doing.say('nothing');
        const next = said.index + (to === 'back' ? -1 : 1);
        if (next < 0 || next >= played.scenes.length) return doing.say(next < 0 ? 'first' : 'last');
        nano.set({ text: said.text, ask: said.ask });
        await perform(map, played.scenes, signal, played.versus, next, to === 'on' ? undefined : next + 1);
      },
      say(what) {
        keep();
        nano.set({ phase: said.stops.length || said.answer ? 'done' : 'idle', problem: { say: talkDict[lang][what] } });
      },
    };
    /** The planet that turned while it was being looked for stops, and what was looked at comes back. */
    const back = () => {
      hurry();
      turner?.stop();
      turner = null;
      if (left) map.flyTo(left);
      left = null;
    };
    /** Everything as it was before these words: the picture, what was said over it and what "once more" means. */
    const keep = () => {
      asked = previous;
      if (said.stops.length || said.answer) lift(map, 'words');
      back();
      nano.set({ ...said, steps, open: true, phase: 'done', there: true, paused: false, problem: null, ms: null, down: nano.get().down });
      document.documentElement.toggleAttribute('data-show', false);
    };
    /** What the map did not find or understand is asked of the encyclopedia and of the model. */
    const rescue = async () => {
      const { problem, stops, answer } = nano.get();
      if (signal.aborted || ready || !problem || stops.length || answer) return;
      if (typeof problem === 'object' ? !('missing' in problem) : problem === 'noRoute') return;
      nano.set({ problem: null, phase: 'looking' });
      if (!(await tellInstead(text, doing)) && !signal.aborted) fail(problem);
    };
    /** A failure that was said stays said. */
    const finish = () => {
      if (!signal.aborted && !nano.get().problem) nano.set({ phase: 'done', there: true });
    };
    const way = ready || chosen ? null : readTrip(text, here, hasMoon());
    if (way && (!way.if || (await isThere(way.if, lang, signal)))) return void (signal.aborted || depart(way.to, way.then));
    if (signal.aborted) return;
    if (here) {
      nano.set({ phase: 'looking' });
      lift(map, 'words');
      const look = lookNow();
      const stage: BodyStage = {
        show: (scenes, versus = false) => perform(map, scenes, signal, versus),
        async fly(what) {
          if (!what) return;
          nano.set({ phase: 'show' });
          await play(Array.isArray(what) ? map.play(what) : what, signal);
        },
        dress(ids) {
          map.setOverlay(ROUTE, null);
          go({ panel: null, object: null, here: null, bodyLayers: { ...bodyBefore!.bodyLayers, ...Object.fromEntries(ids.map((id) => [id, bodyBefore!.bodyLayers[id] ?? null])) } });
        },
        lasting() {
          const now = lookNow();
          const { bodyLayers, ...rest } = bodyBefore!;
          // Only what these words have changed: a layer of the show before them still goes with Nano.
          const layers = { ...bodyLayers };
          for (const id of new Set([...Object.keys(look.bodyLayers), ...Object.keys(now.bodyLayers)])) {
            if (!(id in now.bodyLayers)) delete layers[id];
            else if (!(id in look.bodyLayers) || look.bodyLayers[id] !== now.bodyLayers[id]) layers[id] = now.bodyLayers[id]!;
          }
          bodyBefore = {
            bodyLayers: layers,
            time: now.time === look.time ? rest.time : now.time,
            even: now.even === look.even ? rest.even : now.even,
            flat: now.flat === look.flat ? rest.flat : now.flat,
          };
        },
        line: (points) => map.setOverlay(ROUTE, points && wayOf(points)),
        travel: depart,
      };
      // Time and light are changed without a layer: they come back as well.
      bodyBefore ??= lookNow();
      const { answerOnBody } = await import('./body-run');
      await answerOnBody(text, doing, stage);
      return finish();
    }
    /** Most answers are there at once. For the others the planet comes to the middle and turns. */
    const from = map.camera();
    const slow = setTimeout(() => {
      if (signal.aborted || turner || !['thinking', 'looking'].includes(nano.get().phase) || nano.get().answer) return;
      lift(map, 'line');
      if (from.zoom >= 3) left = from;
      turning = orbit(map, signal);
    }, from.zoom < 3 ? 350 : 700);
    hurry = () => clearTimeout(slow);
    // A question of several parts, and what only the encyclopedia or a clock knows. What is about the user goes to its own readers.
    const teller = ready || chosen || READERS.some((r) => OWN.has(r) && r(text, lang, before)) ? null : readTell(text, READERS);
    if (teller) {
      nano.set({ phase: 'looking' });
      if (await teller(doing)) return finish();
      if (signal.aborted) return;
    }
    let other: ReturnType<Reader> = null;
    for (const r of ready || chosen ? [] : READERS) {
      other = r(text, lang, before);
      if (!other) continue;
      if (OWN.has(r)) nano.set({ ask: (ask = { ...ask, own: true }) });
      break;
    }
    if (other) {
      nano.set({ phase: 'looking' });
      await other(doing);
      return finish();
    }
    doing.text = meant;
    // "Closer" and "at night" name no place: there is nothing to look for.
    const talk = readTalk(meant, before)?.do;
    if (!ready && !chosen && (!talk || talk === 'plan')) {
      // The index answers at once; when it does not, the request is read without it.
      await Promise.race([meet(meant, lang, signal), wait(2500, signal)]).catch(() => {});
      if (signal.aborted) return;
      const doubt = doubtIn(meant, lang);
      if (doubt && 'chosen' in doubt) doing.chosen = chosen = doubt.chosen;
      else if (doubt) {
        const rows = doubt.rows.map((r) => ({ name: r.name, value: r.value, run: () => void show(text, r.plan, undefined, r.chosen) }));
        doing.answer({ title: mindDict[lang].which, text: '', rows });
        return finish();
      }
    }
    if (chosen && !chosen.place) {
      nano.set({ phase: 'looking' });
      chosen = { ...chosen, place: await countryOf(chosen.name, lang) ?? (await find(chosen.name, lang, null, signal)) };
      if (signal.aborted) return;
      doing.chosen = chosen;
    }
    if (two) nano.set({ next: two.next });
    const act = ready ? null : (LATER.map((r) => r(meant, lang, before)).find((x) => x) ?? null);
    if (act) {
      nano.set({ phase: 'looking' });
      await act(doing);
      await rescue();
      return finish();
    }
    hurry();
    if (!turner) {
      lift(map, 'line');
      if (from.zoom >= 3) left = from;
      turning = orbit(map, signal);
    }
    const read = ready ? { plan: ready, ms: null, down: nano.get().down } : await understand(meant, lang, signal, last);
    if (signal.aborted) return;
    nano.set({ ms: read.ms, down: read.down ?? nano.get().down, phase: 'looking' });
    const question = 'ask' in read && read.ask ? asQuestion(read.ask, read.plan?.places ?? [], meant) : null;
    if (question) {
      await answerTo(question, doing);
      await rescue();
      return finish();
    }
    if (!ready && (await tellPlan(read.plan, doing))) return finish();
    if (!read.plan) {
      const k = await askKnow(meant, doing);
      if (signal.aborted) return;
      if (k && k.sure >= 0.95) {
        await carryTold(tell(k, tongue(doing.text, lang)), doing);
        return finish();
      }
      fail('notUnderstood');
      // Only where the administrator keeps a journal, and the user is told of it.
      if (mayTell(!!ask.own, text) && (await tellUnread(text)) && !signal.aborted) nano.set({ problem: { say: `${nanoDict[lang].notUnderstood} ${selfDict[lang].logged}` } });
      return;
    }
    asked = [text, read.plan, ask];
    await carry(read.plan, ready?.known, ready?.light);
    await rescue();
  } catch (e) {
    if (signal.aborted) return;
    if (!(e instanceof Left)) console.error(e);
    // The map was taken by hand: what was said stays, and so does the map.
    nano.set({ phase: nano.get().stops.length ? 'done' : 'idle', there: true, ...(!(e instanceof Left) && !nano.get().stops.length && { problem: e instanceof ApiError && e.code === 'skill_closed' ? shut() : ('notUnderstood' as const) }) });
  } finally {
    hurry();
    over(picture.step(text));
    if (run === mine) {
      // Nothing was found to show: the map is where it was before the words.
      if (left && nano.get().problem && !nano.get().stops.length) map.flyTo(left);
      if (nano.get().phase === 'idle') playing?.stop();
      document.documentElement.toggleAttribute('data-show', false);
    }
  }
}

const shut = (): Problem => {
  const say = selfDict[settings.get().language];
  return { say: `${say.skillClosed}. ${say.skillClosedText}` };
};
/** To the next of several orders; what came of the last one is remembered. */
export function stepOn() {
  const { steps, problem } = nano.get();
  if (!steps || steps.at + 1 >= steps.list.length) return;
  const at = steps.at + 1;
  void show(steps.list[at]!, undefined, undefined, undefined, { ...steps, at, held: false, bad: problem ? [...steps.bad, steps.at] : steps.bad });
}

const SAME = ['bodyLayers', 'time', 'even', 'flat', 'layers', 'sky', 'hexes', 'panel', 'object', 'thing', 'here', 'flyer', 'via', 'profile', 'area', 'style', 'events'] as const satisfies readonly (keyof Nav)[];
/** What the map and the panel are before a request, and how to have them again. */
function pictureOf(map: JafariMap, askedBefore: typeof asked) {
  const n = nav.get();
  const kept = Object.fromEntries(SAME.map((k) => [k, n[k]])) as Partial<Nav>;
  const { style, theme, language } = settings.get();
  const camera = map.camera();
  const said: State = nano.get();
  const [times, was] = [led, { before, bodyBefore, last, played }];
  return {
    /** `null`: nothing of it has changed. */
    step(what: string): Step | null {
      const now = nav.get();
      const s = settings.get();
      const dressed = SAME.some((k) => k !== 'panel' && JSON.stringify(now[k]) !== JSON.stringify(n[k]));
      const looks = s.style !== style || s.language !== language;
      if (led === times && !dressed && !looks) return null;
      return {
        what,
        ...(!looks && { map: true as const }),
        undo() {
          refine(kept);
          settings.set({ style, theme, language });
          ({ before, bodyBefore, last, played } = was);
          asked = askedBefore;
          dayAgain();
          map.setOverlay(ROUTE, null);
          const told = said.stops.length > 0 || !!said.answer;
          if (said.open) lift(map, told ? 'words' : null);
          if (led !== times) map.flyTo(camera);
          nano.set({ ...said, open: true, steps: null, phase: told ? 'done' : 'idle', there: true, paused: false, problem: null });
        },
      };
    },
  };
}

/** A request of a link is run at once only when it is plainly a show: nothing of the user, no model and no file to be made. */
const isPlain = (text: string, lang: Language) => {
  if (sampleOf(text) || readStory(text, lang, null) || readHistory(text, lang, null)) return true;
  if (READERS.some((r) => r(text, lang, null))) return false;
  const { sure, plan } = readSimply(text);
  return sure && plan!.do !== 'report';
};
/** The words are of somebody else: only text, and it is seen before anything is done with it. */
export function openLinked(link: string) {
  const text = cleanText(link);
  if (!text) return;
  if (!mapState.get().world && isPlain(text, settings.get().language)) return void show(text);
  leaveShow();
  nano.set({ ...START, open: true, draft: text });
}

/** The greatest ones that are not all at the same place: a swarm of aftershocks is one stop. */
export function apart(top: readonly Happening[], most: number): Happening[] {
  const out: Happening[] = [];
  for (const e of top) {
    if (out.length === most) break;
    if (out.every((x) => haversine(x.position, e.position) > 700_000)) out.push(e);
  }
  return out;
}

export function skip() {
  skipping = true;
  playing?.stop();
}
export function pause(on: boolean) {
  playing?.pause(on);
  nano.set({ paused: on });
}
/** Ends the show where it is. */
export function leaveShow() {
  greeted();
  run?.abort();
  run = null;
  playing?.stop();
  playing = null;
  document.documentElement.toggleAttribute('data-show', false);
}
export function halt() {
  if (isFilming()) return dropFilm();
  const { stops, steps } = nano.get();
  leaveShow();
  hushShow();
  // Whoever stops a flight does not want the next one to begin.
  nano.set({ phase: stops.length ? 'done' : 'idle', there: true, steps: steps && { ...steps, held: true } });
}
/** Closes it, and the map has again what it had before. */
export function closeNano() {
  leaveShow();
  dropFilm();
  const { map } = mapState.get();
  if (map) {
    lift(map, null);
    map.setOverlay(ROUTE, null);
  }
  // On the way each world gets its own when it is left.
  if (!mapState.get().going) refine(asBefore());
  dropMapSteps();
  dayAgain();
  before = bodyBefore = null;
  trip = null;
  onBody.spot = null;
  last = null;
  played = null;
  asked = null;
  nano.set({ ...START });
}
