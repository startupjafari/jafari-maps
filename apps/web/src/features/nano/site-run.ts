import type { Bounds, Language, LngLat } from '@jafari/maps';
import { FileDown } from 'lucide-react';
import { createElement } from 'react';
import { t } from '../../i18n';
import { siteDict } from '../../i18n/nano-site';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { api, ApiError, isAbort, nearestSettlement, reverse } from '../../lib/api';
import { datasets } from '../../lib/data';
import { haversine } from '../../lib/geo';
import { download } from '../../lib/share';
import { getHexes } from '../analytics/api';
import { asked } from '../analytics/model';
import { catalogStore } from '../layers/store';
import { CITIES } from './cities';
import { frameOf } from './day-run';
import { find, type Place, squareAround } from './facts';
import { toCsv } from './own-table';
import { near } from './show';
import { DRAWS, KINDS, type Site } from './site-kinds';
import { nameSpot } from './site-name';
import { choose, coverage, type Marks, markAll, type Others, POOR, type Sites } from './site-score';
import SiteView from './SiteView';
import type { SiteAsk } from './site-words';
import { nano } from './store';
import type { Answer, Doing } from './turns';

export interface Spot {
  /** The number of its cell. */
  cell: number;
  /** "Турксибский район, улица Шолохова". */
  name: string;
  at: LngLat;
}
export interface Choice {
  kind: Site;
  town: string;
  sites: Sites;
  marks: Marks;
  spots: Spot[];
  lang: Language;
}

const TOWNS = new Set(['city', 'town', 'village', 'hamlet', 'suburb']);
const MOST = 5;
/** A side of a window is not longer, degrees of latitude; the server takes 0.8. */
const WIDEST = 0.78;

/** The town itself; where the map has only its middle, a square as large as such towns are. */
export function windowOf(p: Pick<Place, 'at' | 'bounds' | 'class'>): Bounds {
  const box = p.bounds ?? squareAround(p.at, p.class === 'city' ? 34 : p.class === 'town' ? 14 : 7);
  const most = squareAround(p.at, WIDEST * 111.3);
  return [Math.max(box[0], most[0]), Math.max(box[1], most[1]), Math.min(box[2], most[2]), Math.min(box[3], most[3])];
}

const sitesOf = (kind: Site, bbox: Bounds, dataset: string, signal: AbortSignal): Promise<Sites> => {
  const k = KINDS[kind];
  return askSites({ dataset, bbox: asked(bbox), radius: k.radius, groups: [{ id: 'rivals', layers: k.rivals }, ...k.draws.map((d) => ({ id: d, layers: DRAWS[d] }))] }, signal);
};
/** The server prepares the layers of a country when it is asked for them the first time. */
export async function askSites(body: object, signal: AbortSignal): Promise<Sites> {
  for (let i = 0; ; i++) {
    try {
      return await api<Sites>('/analytics/sites', { method: 'POST', body, signal });
    } catch (e) {
      if (!(e instanceof ApiError) || ![429, 503].includes(e.status) || i > 9) throw e;
      await new Promise((r) => setTimeout(r, Math.min(3, e.retryAfter ?? 1) * 1000));
      signal.throwIfAborted();
    }
  }
}

/** The same places and people in a town and in the three large ones nearest to it. */
async function beside(kind: Site, place: Place, lang: Language, dataset: string, signal: AbortSignal): Promise<{ here: Others; others: Others[] } | null> {
  const layers = Object.fromEntries(KINDS[kind].rivals.map((l) => [l.id, l.categories.length ? l.categories : (true as const)]));
  const one = async (name: string, at: LngLat): Promise<Others> => {
    const common = { dataset, bbox: squareAround(at, 16), resolution: 6, words: {} };
    const [o, p] = await Promise.all([getHexes({ ...common, measure: 'count', layers }, signal), getHexes({ ...common, measure: 'population', layers: {} }, signal)]);
    if (o.partial) throw new Error('not all countries are ready');
    return { name, objects: o.total, people: p.total };
  };
  const list = CITIES.map((c) => ({ c, m: haversine([near(c.at, place.at[0])[0], c.at[1]], place.at) })).filter((x) => x.m > 40_000 && x.m < 2_000_000).sort((a, b) => a.m - b.m).slice(0, 3);
  const here = await one(place.name, place.at).catch(() => null);
  const others = await Promise.all(list.map(({ c }) => one(c.names[lang], [((c.at[0] + 540) % 360) - 180, c.at[1]]).catch(() => null)));
  return here && { here, others: others.filter((o) => o !== null) };
}

export async function carry(d: Doing, ask: SiteAsk) {
  const w = siteDict[d.lang];
  const f = makeFormat(d.lang, t().units);
  const n = (v: number, digits = 0) => num(d.lang, v, digits);
  const dataset = datasets.get().current;
  if (!ask.kind) return d.answer(w.what(Object.values(KINDS).map((k) => k.one[d.lang]).join(', ')));
  const kind = KINDS[ask.kind];
  if (!dataset) return d.answer(w.busy);

  let place: Place | null = null;
  if (ask.town) {
    place = await find(ask.town, d.lang, null, d.signal);
    if (d.signal.aborted) return;
    if (!place) return d.answer(w.notFound(ask.town));
    if (['country', 'region'].includes(place.class)) return d.answer(w.notTown(place.name));
  } else {
    const camera = d.map.camera();
    place = d.last?.places.findLast((p) => TOWNS.has(p.class)) ?? null;
    if (!place && camera.zoom >= 9) {
      const hit = await nearestSettlement(camera.center, d.lang, dataset.id, d.signal).catch(() => null);
      place = hit && { name: hit.name, at: hit.position, class: hit.class, bounds: hit.bbox, land: null };
    }
    if (d.signal.aborted) return;
    if (!place) return d.answer(w.town);
  }
  const town = place.name;

  await d.tour([], null);
  nano.set({ phase: 'looking' });
  const window = windowOf(place);
  d.map.flyTo({ center: near(place.at, d.map.camera().center[0]), zoom: 10, pitch: 0, bearing: 0 });
  const known = beside(ask.kind, place, d.lang, dataset.id, d.signal).catch(() => null);
  // Other countries may still be getting ready: the answer does not wait for them.
  const enough = new Promise<null>((r) => setTimeout(() => r(null), 1500));
  let sites: Sites;
  try {
    sites = await sitesOf(ask.kind, window, dataset.id, d.signal);
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    if (!(e instanceof ApiError)) throw e;
    return d.answer(e.code === 'no_population_data' ? w.noPeople : w.busy);
  }
  const marks = markAll(sites, kind.weights, kind.draws);
  // Some of them are in the next town.
  const best = choose(sites, marks, MOST + 5);
  if (d.signal.aborted) return;
  if (!best.length) return d.answer(w.empty);
  const names = await Promise.all(best.map((i) => reverse(sites.centres[i]!, d.lang, dataset.id, 8, d.signal).then((h) => nameSpot(h, town, w.by), () => ({ name: '', at: null }))));
  const own = best.flatMap((cell, i) => (names[i] ? [{ cell, name: names[i].name || town, at: names[i].at ?? sites.centres[cell]! }] : []));
  const spots = (own.length ? own : best.map((cell) => ({ cell, name: town, at: sites.centres[cell]! }))).slice(0, MOST);
  const cover = await Promise.race([known, enough]);
  if (d.signal.aborted) return;

  const choice: Choice = { kind: ask.kind, town, sites, marks, spots, lang: d.lang };
  const many = kind.many[d.lang];
  const reach = f.distance(kind.radius);
  const first = spots[0]!;
  const reasons = (s: Spot) => [w.people(n(round(sites.people[s.cell]!)), reach), w.rivals(n(sites.counts.rivals![s.cell]!), many), w.each(n(round(marks.each[s.cell]!)))].join(', ');
  const rate = cover && coverage(cover.here, cover.others);
  const total = sites.totals.rivals ?? 0;
  const none = total < 3 && sites.population > 20_000;
  const poor = !none && !!rate && rate.times >= POOR;
  const warning = none ? w.none(many, town) : poor ? w.poor(many, town, n(rate.times, rate.times < 10 ? 1 : 0), cover!.others.map((o) => o.name).join(', ')) : '';
  const layers = catalogStore.get().catalog?.layers ?? [];
  const sources = sites.sources.map((id) => layers.find((l) => l.source?.id === id)?.source?.attribution ?? 'Kontur Population, CC BY 4.0');
  const answer: Answer = {
    title: warning ? w.unsure(town) : ask.lack ? w.lack(many, town, first.name) : w.title(kind.one[d.lang], town, first.name),
    text: [warning, w.best(first.name, reasons(first)), spots.length > 1 && w.next(spots.slice(1, 3).map((s) => s.name).join('; ')), w.unknown].filter(Boolean).join(' '),
    note: [w.note(reach, [...new Set(sources)].join(', ')), !rate && w.unchecked].filter(Boolean).join(' '),
    view: () => createElement(SiteView, { choice }),
    actions: [{ label: w.csv, icon: FileDown, run: () => download(`${w.file} ${town}.csv`, csvOf(choice), 'text/csv;charset=utf-8') }],
  };
  d.answer(answer);

  nano.set({ phase: 'show', there: true });
  await new Promise((r) => setTimeout(r, 80));
  if (d.signal.aborted) return;
  const lon = d.map.camera().center[0];
  const whole = frameOf([...spots.map((s) => s.at), place.at]);
  if (!whole) return;
  const shot = { ...whole, zoom: Math.min(whole.zoom!, 12.5), center: near(whole.center!, lon) };
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const playing = d.map.play(still ? [{ ...shot, ms: 0 }] : [{ ...shot, ms: 2200, hold: 700 }, { center: near(first.at, lon), zoom: 14, pitch: 50, bearing: -20, ms: 2600, hold: 1200 }, { ...shot, ms: 2200 }]);
  const stop = () => playing.stop();
  d.signal.addEventListener('abort', stop, { once: true });
  await playing.done;
  d.signal.removeEventListener('abort', stop);
}

/** The population is an estimate: more digits would promise what is not known. */
export const round = (v: number) => (v < 100 ? Math.round(v / 10) * 10 : Number(v.toPrecision(2)));

export function csvOf(c: Choice): string {
  const { sites, marks, spots, lang } = c;
  return toCsv(
    siteDict[lang].sheet,
    spots.map((s, i) => [i + 1, s.name, Math.round(marks.score[s.cell]!), round(sites.people[s.cell]!), sites.counts.rivals![s.cell]!, round(marks.each[s.cell]!), +s.at[1].toFixed(6), +s.at[0].toFixed(6)]),
    lang === 'en' ? ',' : ';',
  );
}
