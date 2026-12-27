import type { LngLat } from '@jafari/maps';
import { FileDown } from 'lucide-react';
import { t } from '../../i18n';
import { landDict } from '../../i18n/nano-land';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { unitName } from '../../i18n/units';
import { api, ApiError, getFeature, isAbort, isPartial, search } from '../../lib/api';
import type { CatalogLayer } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { boundsOf, densify, distance, haversine, lineLength, ringArea, selfIntersects } from '../../lib/geo';
import { download } from '../../lib/share';
import { catalogStore } from '../layers/store';
import { lineHeights, samples } from '../measure/heights';
import { measure } from '../measure/store';
import { frameOf } from './day-run';
import { find, known, peopleIn, type Place } from './facts';
import { boxOf, compute, groundOf, heightsAlong, WIDEST } from './land-data';
import { bendOf, type Done, type Job, type Plot } from './land-jobs';
import { BEND, drop, ERROR, linkOf } from './land-math';
import { kept } from './land-model';
import type { LandAsk } from './land-read';
import { land, LEAST, needOf, NOTHING, type Painted, type Params, PARAMS } from './land-store';
import LandView from './LandView';
import { forms } from './plan';
import { near } from './show';
import { nano } from './store';
import type { Answer, Doing, How } from './turns';

/** The source of a height, and as near as a cell is worth being. */
const FINE = 30;
/** A plot for a dig is small: its edge is counted closer than the points of the model. */
const FINER = 4;
const round = (v: number) => (v ? Number(v.toPrecision(2)) : 0);
const words = () => landDict[land.get().lang];
const tools = () => {
  const { lang } = land.get();
  const f = makeFormat(lang, t().units);
  const m = unitName('m', lang);
  return {
    d: landDict[lang], f, lang,
    n: (v: number, digits = 0) => num(lang, v, digits),
    metres: (v: number, digits = 0) => `${num(lang, v, digits)}\u00A0${m}`,
    /** What is counted by cells of 30 m has no more figures than that. */
    area: (v: number) => f.area(round(v)),
    share: (v: number) => (v > 0 && v < 0.01 ? `<\u00A01\u00A0%` : `${num(lang, Math.round(v * 100))}\u00A0%`),
    slope: (v: number) => `${num(lang, v * 100, v < 0.0995 ? 1 : 0)}\u00A0% (${num(lang, (Math.atan(v) * 180) / Math.PI, 1)}°)`,
  };
};
const nameAt = (i: number) => land.get().names[i] || words().point(i + 1);

/** Said instead of an answer: there is nothing to count from. */
class Plain extends Error {
  constructor(readonly answer: { title: string; text: string }) {
    super(answer.title);
  }
}
type Told = { answer: Pick<Answer, 'title' | 'text' | 'rows' | 'note' | 'how'>; painted: Painted };

const spotRow = (name: string, value: string, at: LngLat) => ({ name, value, place: { name, at, class: 'place', bounds: boxOf([at], 700), land: null } satisfies Place });

/** Where it is looked when no plot is drawn: this far to every side of the point. */
const SIDE = 5_000;

async function tell(ask: LandAsk, points: readonly LngLat[], p: Params, signal: AbortSignal): Promise<Told> {
  const { d, f, n, metres, area, share, slope } = tools();
  const dataset = datasets.get().current;
  if (!dataset) throw new Plain(d.busy);
  const line = [...points];

  if (ask.do === 'size') {
    if (ask.of === 'length') {
      const v = lineLength(line);
      const answer = ask.to ? { title: d.a.straight(nameAt(0), nameAt(1), f.distance(v)), text: d.a.straightText } : { title: d.a.length(f.length(v)), text: d.a.straightText };
      return { answer, painted: NOTHING };
    }
    if (selfIntersects(line)) throw new Plain(d.a.crossing);
    return { answer: { title: d.a.area(f.area(ringArea(line))), text: d.a.perimeter(f.length(lineLength([...line, line[0]!]))) }, painted: NOTHING };
  }
  if (ask.do === 'house') {
    const { model } = land.get();
    if (model) return { answer: { title: d.modelName(model.name), text: d.modelText(n(model.colors.length), model.size.map((v) => metres(v * p.scale, 1)).join(' × ')) }, painted: NOTHING };
    if (selfIntersects(line)) throw new Plain(d.a.crossing);
    return { answer: { title: d.a.house(metres(p.height, p.height % 1 ? 1 : 0)), text: d.a.houseText(f.area(ringArea(line)), d.a.houseFloors(n(Math.max(1, Math.round(p.height / 3))))), note: d.a.houseNote }, painted: NOTHING };
  }

  if (ask.do === 'profile' || ask.do === 'link') {
    const length = distance(line[0]!, line[1]!);
    if (ask.do === 'link' && length > 200_000) throw new Plain(d.tooFar(f.distance(200_000)));
    const { step, points: at } = samples(densify(line), length);
    const heights = await heightsAlong(at, dataset.id, signal);
    const all = lineHeights(heights, step);
    if (!all) throw new Plain(d.noHeights);
    const [a, b] = [nameAt(0), nameAt(1)];
    // The step of the model itself is told by the profile below; here that of the samples.
    const note = [d.source].join(' ');
    if (ask.do === 'profile') {
      const { ascent, descent, min, max } = all.profile;
      return { answer: { title: d.a.profile(a, b), text: d.a.profileText(f.length(length), metres(ascent), metres(descent), metres(min), metres(max)), note, how: { sources: [{ name: d.source }], steps: [{ name: d.how.cell, value: metres(step) }] } }, painted: NOTHING };
    }
    const link = linkOf(heights, length, p.above, p.target, p.mhz, BEND.radio);
    if (!link) throw new Plain(d.noHeights);
    const where = f.distance(link.at * length);
    const clear = link.least >= 0 && (link.zone === null || link.zone >= 0.6);
    const title = (link.least < 0 ? d.a.linkNo : clear ? d.a.linkYes : d.a.linkZone)(a, b);
    const text = [
      f.length(length) + '.',
      link.least < 0 ? d.a.linkCut(metres(-link.least), where) : d.a.linkText(metres(link.least), where),
      link.least >= 0 && (link.zone === null ? d.a.noMhz : d.a.linkFree(share(Math.min(1, link.zone)))),
      d.a.heights(metres(p.above), metres(p.target)),
    ].filter(Boolean).join(' ');
    const how: How = { sources: [{ name: d.source }], method: [d.how.view(share(BEND.radio)), p.mhz && d.how.zone].filter(Boolean).join(' '), steps: [{ name: d.how.cell, value: metres(step) }, { name: d.how.curve, value: metres(drop(length, BEND.radio), 1) }] };
    return { answer: { title, text, note, how }, painted: { ...NOTHING, lines: [{ tone: 'line', line }] } };
  }

  // Everything else is counted cell by cell.
  const ring = points.length > 2 ? line : null;
  if (ring && needOf(ask) !== 'one' && selfIntersects(ring)) throw new Plain(d.a.crossing);
  let margin = 0;
  let step = FINE;
  if (ask.do === 'view' || ask.do === 'mast') margin = Math.min(50, Math.max(0.3, p.km)) * 1000 * 1.01;
  else if (ask.do === 'trace') margin = Math.max(1000, distance(line[0]!, line[1]!) * 0.25);
  else if (ask.do === 'dig') [margin, step] = [60, FINER];
  // What is around decides whether a place stands above it.
  else if (ask.do === 'energy' && ask.of === 'wind') margin = ring ? 2500 : SIDE;
  else margin = ring ? 100 : SIDE;
  const box = boxOf(line, margin);
  if (Math.max(distance([box[0], box[1]], [box[0], box[3]]), distance([box[0], box[1]], [box[2], box[1]])) > WIDEST) throw new Plain(d.tooFar(f.distance(ask.do === 'trace' ? WIDEST / 1.5 : WIDEST)));
  const cover = ask.do !== 'view' && ask.do !== 'mast' && ask.do !== 'dig';
  const ground = await groundOf(box, step, cover, dataset.id, signal);
  if (!ground) throw new Plain(d.noHeights);
  const { grid } = ground;
  const look = { at: line[0]!, above: p.above, target: p.target, reach: margin / 1.01, bend: bendOf(p.mhz), ...(p.mhz && { mhz: p.mhz }) };
  const job: Job =
    ask.do === 'view' || ask.do === 'mast' ? { do: 'sight', look }
    : ask.do === 'dig' ? { do: 'dig', ring: line, level: p.level }
    : ask.do === 'trace' ? { do: 'trace', from: line[0]!, to: line[1]!, weights: p.weights }
    : ask.do === 'slopes' ? { do: 'slopes', ring, than: p.than, steeper: ask.steeper }
    : { do: ask.of, ring };
  const done: Done = await compute(grid, job, signal);
  const steps: { name: string; value: string }[] = [{ name: d.how.step, value: metres(grid.detail) }, { name: d.how.cell, value: metres(ground.cell) }];
  const sources = [{ name: d.source }, ...(cover && grid.cover ? [{ name: d.osm }] : [])];
  const note = [d.model(metres(grid.detail)), cover && (ground.coverZoom === null ? d.noCover : d.coverNote(ground.coverZoom)), sources.map((s) => s.name).join(', ') + '.'].filter(Boolean).join(' ');
  const painted = { ...NOTHING, areas: 'paint' in done ? done.paint : [] };

  if (done.do === 'sight') {
    const { circle, seen, touched, unknown, far } = done;
    if (!circle || unknown === circle) throw new Plain(d.noHeights);
    const radius = f.distance(look.reach);
    const all = seen + touched;
    const text = ask.do === 'view'
      ? d.a.viewText(share(all / circle), radius, metres(p.above, p.above % 1 ? 1 : 0), f.distance(far?.m ?? 0), d.sides[Math.round((far?.bearing ?? 0) / 45) % 8]!)
      : [d.a.mastText(share(all / circle), radius, metres(p.above), metres(p.target)), p.mhz ? d.a.zone(area(seen), area(touched)) : d.a.noMhz].join(' ');
    return {
      answer: {
        title: (ask.do === 'view' ? d.a.view : d.a.mast)(area(all)),
        text: [text, unknown > circle * 0.005 && d.a.unknown(share(unknown / circle))].filter(Boolean).join(' '),
        note,
        how: { sources, method: [d.how.view(share(look.bend)), p.mhz && d.how.zone].filter(Boolean).join(' '), steps: [...steps, { name: d.how.curve, value: metres(drop(look.reach, look.bend), 1) }], limits: d.model(metres(grid.detail)) },
      },
      painted,
    };
  }
  if (done.do === 'dig') {
    const { dig } = done;
    if (!dig) throw new Plain(d.noHeights);
    const m3 = (v: number) => `${n(round(v))}\u00A0${d.m3}`;
    const poor = Math.max(dig.cut, dig.fill) < dig.noise * 1.5;
    return {
      answer: {
        title: d.a.dig(m3(dig.cut), m3(dig.fill)),
        text: [poor && d.a.digNoise, d.a.digText(f.area(dig.area), metres(dig.level, 1), metres(dig.low), metres(dig.high)), d.a.digError(m3(dig.noise))].filter(Boolean).join(' '),
        note,
        how: { sources, method: `${d.how.dig} ${d.how.digNoise(metres(dig.steep ? ERROR.steep : ERROR.even))}`, steps: [...steps, { name: d.how.error, value: `±${m3(dig.noise)}` }], limits: d.model(metres(grid.detail)) },
      },
      painted,
    };
  }
  if (done.do === 'trace') {
    const { trace } = done;
    if (!trace || ask.do !== 'trace') throw new Plain(d.noWay);
    const over = (['road', 'water', 'built', 'forest', 'wet'] as const).filter((k) => trace.over[k] > 0).map((k) => `${d.a.over[k]} ${f.distance(trace.over[k])}`).join(', ');
    const { straight } = trace;
    const saves = straight.cost !== null && straight.cost > trace.cost * 1.01;
    return {
      answer: {
        title: d.a.trace(d.a.of[ask.of], f.distance(trace.length)),
        text: [saves ? d.a.traceText(f.distance(Math.max(0, trace.length - straight.length)), share(1 - trace.cost / straight.cost!)) : d.a.traceSame, over && d.a.traceOver(over), d.a.traceUp(metres(trace.up), slope(trace.steepest)), d.a.traceNot].filter(Boolean).join(' '),
        note,
        how: {
          sources, method: d.how.trace, limits: d.a.traceNot,
          steps: [...steps, ...(['slope', 'water', 'built', 'forest', 'wet', 'road'] as const).map((k) => ({ name: d.weights[k], value: `${k === 'slope' ? '+' : '×'}${n(p.weights[k], 2)}` })), { name: d.how.unit, value: n(round(trace.cost)) }, ...(straight.cost === null ? [] : [{ name: d.how.unitLine, value: n(round(straight.cost)) }])],
        },
      },
      painted: { ...painted, lines: [{ tone: 'line', line }, { tone: 'way', line: trace.line }] },
    };
  }
  const { plots, fits, many } = done;
  const part = share(fits / Math.max(1, done.land));
  if (done.water) steps.push({ name: d.how.water, value: area(done.water) });
  const spots = plots.map((x) => x.at);
  if (ask.do === 'slopes') {
    if (!fits) throw new Plain((ask.steeper ? d.a.steeperNone : d.a.slopesNone)(slope(p.than)));
    return {
      answer: { title: (ask.steeper ? d.a.steeper : d.a.slopes)(slope(p.than), area(fits)), text: [d.a.slopesText(part, n(many)), !ring && d.limit].filter(Boolean).join(' '), rows: plots.map((x, i) => spotRow(d.a.patch(i + 1), `${area(x.area)}, ${slope(x.slope)}`, x.at)), note, how: { sources, method: d.how.slope, steps, limits: d.model(metres(grid.detail)) } },
      painted: { ...painted, spots },
    };
  }
  const sun = ask.do === 'energy' && ask.of === 'sun';
  if (!fits) throw new Plain(sun ? d.a.sunNone : d.a.windNone);
  const rows = plots.map((x, i) => spotRow(d.a.patch(i + 1), sun ? d.a.sunRow(area(x.area), slope(x.slope), share(x.worth!)) : d.a.windRow(area(x.area), metres(x.worth!), slope(x.slope)), x.at));
  const beside = await Promise.all(plots.slice(0, 1).map((x) => around(x, signal)));
  return {
    answer: {
      title: (sun ? d.a.sun : d.a.wind)(area(fits)),
      text: [(sun ? d.a.sunText : d.a.windText)(part), beside[0] && d.a.about(d.a.patch(1), beside[0]), sun ? d.a.sunMiss : d.a.windMiss].filter(Boolean).join(' '),
      rows, note,
      how: { sources, method: sun ? d.how.sun : d.how.wind, steps, limits: sun ? d.a.sunMiss : d.a.windMiss },
    },
    painted: { ...painted, spots },
  };
}

/** People and the nearest known power plant: what is not known is left out. */
async function around(x: Plot, signal: AbortSignal): Promise<string> {
  const { d, f, n } = tools();
  const layer = (catalogStore.get().catalog?.layers ?? []).find((l: CatalogLayer) => l.id === 'wri-power-plants');
  const box = boxOf([x.at], 150_000).map((v) => v.toFixed(2)).join(',');
  const [people, plants] = await Promise.all([
    peopleIn(x.at, 10, signal),
    layer && datasets.get().current ? api<{ layers: Record<string, { marks: { at: LngLat; name?: string }[] }> }>(`/catalog/objects?dataset=${datasets.get().current!.id}&layers=${layer.id}&bbox=${box}&zoom=22`, { signal }).then((a) => a.layers[layer.id]?.marks ?? [], () => []) : [],
  ]);
  const first = plants.filter((m) => m.name).map((m) => ({ name: m.name!, m: haversine(m.at, x.at) })).sort((a, b) => a.m - b.m)[0];
  return [people !== null && d.a.people(n(round(people))), first && d.a.plant(first.name, f.distance(first.m))].filter(Boolean).join('; ');
}

/** The plot, the way or what is seen, for other programs. */
function geoOf(points: readonly LngLat[], painted: Painted): object {
  const feature = (geometry: object, properties: object) => ({ type: 'Feature', properties, geometry });
  const closed = (r: LngLat[]) => [...r, r[0]!];
  return {
    type: 'FeatureCollection',
    features: [
      ...painted.lines.map((l) => feature({ type: 'LineString', coordinates: l.line }, { kind: l.tone })),
      ...painted.areas.map((a) => feature({ type: 'MultiPolygon', coordinates: a.polygons.map((r) => r.map(closed)) }, { kind: a.tone })),
      ...(painted.lines.length || painted.areas.length ? [] : points.length > 2 ? [feature({ type: 'Polygon', coordinates: [closed([...points])] }, {})] : [feature({ type: 'LineString', coordinates: points }, {})]),
    ],
  };
}

function whole(told: Told): Answer {
  const { d } = tools();
  const { ask, points, names } = land.get();
  // The name may have been taken for another place: it is said which one was counted.
  const at = points.length === 1 && names[0] ? d.placeIs(names[0]) : null;
  const some = told.painted.areas.length > 0 || told.painted.lines.length > 0 || points.length > 1;
  return {
    ...told.answer,
    ...(at && { note: [at, told.answer.note].filter(Boolean).join(' ') }),
    view: LandView,
    ...(some && ask && { actions: [{ label: d.geo, icon: FileDown, run: () => download(`${d.file[ask.do]}.geojson`, JSON.stringify(geoOf(points, told.painted)), 'application/geo+json') }] }),
  };
}

/** The answer to what is in the store now; what cannot be counted is said the same way. */
async function answerNow(signal: AbortSignal): Promise<Answer> {
  const { ask, points, params, model } = land.get();
  const d = words();
  const need = needOf(ask!);
  if (points.length < (model ? 1 : LEAST[need])) {
    land.set({ painted: NOTHING });
    return { ...d.prompt[need === 'area' ? 'one' : model ? 'one' : need], view: LandView };
  }
  try {
    const told = await tell(ask!, points, params, signal);
    if (!signal.aborted) land.set({ painted: told.painted });
    return whole(told);
  } catch (e) {
    if (isAbort(e) || signal.aborted) throw e;
    land.set({ painted: NOTHING });
    if (e instanceof Plain) return { ...e.answer, view: LandView };
    if (e instanceof ApiError) return { ...(e.code === 'no_terrain_data' ? d.noHeights : e.status === 404 || e.status === 405 ? d.old : d.busy), view: LandView };
    throw e;
  }
}

let again: AbortController | null = null;
let waiting: ReturnType<typeof setTimeout> | undefined;
/** What was changed under the answer or on the map is counted anew; quick changes only once. */
export function change(patch: Partial<Pick<ReturnType<typeof land.get>, 'points' | 'names' | 'model'>> & { params?: Partial<Params> }, ms = 350) {
  const { params, ...rest } = patch;
  land.set({ ...rest, ...(params && { params: { ...land.get().params, ...params } }) });
  clearTimeout(waiting);
  again?.abort();
  const mine = (again = new AbortController());
  land.set({ counting: true });
  waiting = setTimeout(() => {
    void answerNow(mine.signal)
      .then((answer) => {
        // Another request may have been made meanwhile.
        if (!mine.signal.aborted && nano.get().answer?.view === LandView) nano.set({ answer });
      })
      .catch((e: unknown) => !isAbort(e) && console.error(e))
      .finally(() => again === mine && land.set({ counting: false }));
  }, ms);
}
export function leave() {
  clearTimeout(waiting);
  again?.abort();
}

const KIND_WORD = /^(?:озер|рек|парк|остров|гор|водохранилищ|город|пос[её]л|сел|улиц|проспект|lake|river|park|island|mount|mountain|city|town|village|street)\p{L}*\s+(?=\p{L})|\s+(?:көл|өзен|саяба|арал|тау|қала|ауыл|көше|lake|river|park|island|reservoir|street)\p{L}*$/iu;
/** "Площадь озера Балхаш": the index knows it as "озеро Балхаш", and as Балхаш also the town. */
const OF: readonly (readonly [RegExp, string])[] = [[/^озера\s/i, 'озеро '], [/^реки\s/i, 'река '], [/^горы\s/i, 'гора '], [/^острова\s/i, 'остров '], [/^парка\s/i, 'парк '], [/^водохранилища\s/i, 'водохранилище '], [/^улицы\s/i, 'улица '], [/^проспекта\s/i, 'проспект ']];
/** The valley and its rink are Медеу in the map, whatever people say. */
const SAID: readonly (readonly [RegExp, string])[] = [[/^медео$/i, 'Медеу']];
export const called = (name: string) => [...new Set([...[...OF, ...SAID].filter(([re]) => re.test(name)).map(([re, by]) => name.replace(re, by)), name, name.replace(KIND_WORD, '')])];

/** Two places of one request are beside each other: of all that are called so, the one near `by`. */
const BESIDE = 100_000;
/** A shop or a street with this name in another country is not what was meant. */
const FAR = 300_000;
const WIDELY = new Set(['country', 'region', 'district', 'city', 'town', 'village', 'peak', 'volcano', 'river', 'lake', 'reservoir', 'glacier', 'mountain_pass', 'airport', 'place']);

/** The search had no time for all the countries: that is not "there is no such place". */
class Late extends Error {}

const alike = (a: string, b: string) => a.toLowerCase().replace(/ё/g, 'е') === b.toLowerCase().replace(/ё/g, 'е');
const orLate = (e: unknown): 'late' => {
  if (e instanceof Late) return 'late';
  throw e;
};

async function spot(name: string, by: LngLat | null, d: Doing): Promise<Place | null> {
  const city = called(name).map((x) => known(x, d.lang)).find(Boolean);
  if (city) return city;
  const dataset = datasets.get().current;
  if (!dataset) return null;
  let late = false;
  const near = async (q: string) => {
    const hits = await search({ q, lang: d.lang, near: by!, limit: 6, dataset: dataset.id }, d.signal).catch((e: unknown) => {
      if (isAbort(e)) throw e;
      return null;
    });
    late ||= !hits || isPartial(hits);
    // What is near scores less than what is called exactly so.
    return (hits ?? []).filter((h) => (h.score >= 0.76 || (alike(h.name, q) && h.score > 0.6)) && haversine(h.position, by!) < BESIDE).sort((a, b) => b.score - a.score)[0];
  };
  if (by)
    for (const q of [...new Set(called(name).flatMap(forms))]) {
      const hit = await near(q);
      if (hit) return { name: hit.name || name, at: hit.position, class: hit.class, bounds: hit.bbox, land: null };
    }
  for (const word of called(name)) {
    const p = await find(word, d.lang, null, d.signal);
    // Медео is not Médéa in Algeria.
    if (p && !(by && haversine(p.at, by) > FAR && !(WIDELY.has(p.class) && called(name).flatMap(forms).some((q) => alike(p.name, q))))) return p;
  }
  // `find` does not tell whether all was looked through.
  const last = await search({ q: called(name)[0]!, lang: d.lang, limit: 1, dataset: dataset.id }, d.signal).catch((e: unknown) => {
    if (isAbort(e)) throw e;
    return null;
  });
  if (late || !last || isPartial(last)) throw new Late();
  return null;
}

/** A lake, a park or a street by its name with the size of its outline. */
async function sized(name: string, d: Doing): Promise<Answer | null> {
  const dataset = datasets.get().current;
  if (!dataset) return null;
  const { d: w, f } = tools();
  let length: { name: string; v: number } | null = null;
  for (const q of called(name).flatMap(forms)) {
    const hits = (await search({ q, lang: d.lang, limit: 4, dataset: dataset.id }, d.signal)).filter((h) => h.score >= 0.78);
    for (const h of hits.slice(0, 3)) {
      const card = await getFeature(dataset.id, h.id, d.lang, h.position, d.signal).catch(() => null);
      const at: Place = { name: h.name, at: h.position, class: h.class, bounds: h.bbox, land: null };
      if (card?.area) {
        if (h.bbox) d.map.fitBounds(h.bbox, { padding: 60 });
        return { title: w.a.named(h.name, f.area(card.area)), text: w.a.outline, rows: [{ name: h.name, value: f.area(card.area), place: at }], note: w.osm, how: { sources: [{ name: w.osm }], method: w.a.outline } };
      }
      if (card?.length) length ??= { name: h.name, v: card.length };
    }
    if (length) break;
  }
  return length && { title: `${length.name}: ${f.length(length.v)}`, text: w.a.pieces(f.length(length.v)), note: w.osm };
}

const TOWNS = new Set(['country', 'region']);
/** Where the user is looking: the last place that was shown, or the middle of the map when it is near enough to mean something. */
function here(d: Doing): { name: string | null; at: LngLat } | null {
  const last = d.last?.places.findLast((p) => !TOWNS.has(p.class) && !p.facts);
  if (last && haversine(last.at, d.map.camera().center) < 30_000) return { name: last.name, at: last.at };
  const { center, zoom } = d.map.camera();
  return zoom >= 9 ? { name: null, at: [((center[0] + 540) % 360) - 180, center[1]] } : null;
}

export async function carry(d: Doing, ask: LandAsk) {
  leave();
  const w = landDict[d.lang];
  const params: Params = { ...PARAMS };
  if (ask.do === 'view') Object.assign(params, { above: ask.above ?? 2, km: Math.min(50, ask.km ?? 10) });
  if (ask.do === 'mast') Object.assign(params, { above: ask.above ?? 30, target: ask.target ?? 2, km: Math.min(50, ask.km ?? 20), mhz: ask.mhz });
  if (ask.do === 'link') Object.assign(params, { above: ask.above ?? 10, target: ask.target ?? ask.above ?? 10, mhz: ask.mhz });
  if (ask.do === 'dig') params.level = ask.level;
  if (ask.do === 'slopes') params.than = ask.than ?? (ask.steeper ? 0.3 : 0.05);
  if (ask.do === 'house') params.height = ask.height ?? (ask.floors ? ask.floors * 3 : 30);
  land.set({ ask, lang: d.lang, params, points: [], names: [], painted: NOTHING, counting: false, model: null });
  const need = needOf(ask);
  const found: { name: string | null; at: LngLat }[] = [];
  const names = [ask.place, 'to' in ask ? ask.to : null].filter((x) => x !== null);
  if (ask.do === 'size' && names.length === 1) {
    await d.tour([], null);
    nano.set({ phase: 'looking' });
    const a = await sized(names[0]!, d);
    if (d.signal.aborted) return;
    if (a) return d.answer(a);
    const p = await spot(names[0]!, null, d).catch(orLate);
    if (p === 'late') return d.answer({ ...w.late(names[0]!), view: LandView });
    if (d.signal.aborted) return;
    if (p) d.map.flyTo({ center: near(p.at, d.map.camera().center[0]), zoom: 13 });
    return d.answer({ ...(p ? w.a.unknownSize(p.name) : w.notFound(names[0]!)), view: LandView });
  }
  const screen = d.map.camera();
  for (const name of names) {
    const p = await spot(name, found[0]?.at ?? (screen.zoom >= 8 ? screen.center : null), d).catch(orLate);
    if (p === 'late') {
      await d.tour([], null);
      return d.answer({ ...w.late(name), view: LandView });
    }
    // The first name may have been taken for a place far away: the second one tells where they are.
    if (p && found[0] && haversine(found[0].at, p.at) > BESIDE && !d.signal.aborted) {
      const again = await spot(names[0]!, p.at, d).catch(orLate);
      if (again && again !== 'late' && haversine(again.at, p.at) < BESIDE) found[0] = { name: again.name, at: again.at };
    }
    if (d.signal.aborted) return;
    if (!p) {
      await d.tour([], null);
      return d.answer({ ...w.notFound(name), view: LandView });
    }
    found.push({ name: p.name, at: p.at });
  }
  const drawn = measure.get();
  if (need === 'ring' || need === 'line' || need === 'area') {
    // What was drawn with the ruler is "this plot".
    if (!found.length && drawn.points.length >= (need === 'line' ? 2 : 3) && (need === 'line' || drawn.kind === 'area')) {
      found.push(...drawn.points.map((at) => ({ name: null, at })));
      measure.set({ points: [] });
    } else if (need === 'area' && !found.length) {
      const h = here(d);
      if (h) found.push(h);
    }
    // The project of last time, unless another place or height is asked for.
    if (ask.do === 'house' && !found.length) {
      const old = kept();
      if (old) {
        found.push(...old.points.map((at) => ({ name: null, at })));
        if (ask.height === null && ask.floors === null) params.height = old.height;
      }
    }
  } else if (need === 'one' && !found.length) {
    const h = here(d);
    if (h) found.push(h);
  }
  await d.tour([], null);
  // A plot is not a point: the map only goes to where it will be drawn.
  const go = need === 'ring' && found.length === 1 ? found.pop() : null;
  land.set({ params, points: found.map((x) => x.at), names: found.map((x) => x.name) });
  nano.set({ phase: 'looking' });
  const answer = await answerNow(d.signal);
  if (d.signal.aborted) return;
  d.answer(answer);
  nano.set({ phase: 'show', there: true });
  // The card has its size only when it is drawn: the camera leaves that part free.
  await new Promise((r) => setTimeout(r, 250));
  if (d.signal.aborted) return;
  if (go) return void d.map.flyTo({ center: near(go.at, d.map.camera().center[0]), zoom: 15.5 });
  const { points, painted } = land.get();
  if (!points.length) return;
  const reach = ask.do === 'view' || ask.do === 'mast' ? params.km * 1000 : need === 'area' && points.length < 3 ? SIDE : 0;
  if (ask.do === 'house') return void d.map.flyTo({ center: near(points[0]!, d.map.camera().center[0]), zoom: 16.5, pitch: 55 });
  const box = reach ? boxOf(points, reach) : boundsOf([...points, ...painted.lines.flatMap((l) => l.line)]);
  if (!box) return;
  const shot = frameOf([[box[0], box[1]], [box[2], box[3]]]);
  if (shot) await d.map.play([{ ...shot, center: near(shot.center!, d.map.camera().center[0]), ms: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 1800 }]).done;
}
