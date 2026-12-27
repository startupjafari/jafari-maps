import type { Bounds, Language, LngLat } from '@jafari/maps';
import { FileDown } from 'lucide-react';
import { t } from '../../i18n';
import { bizDict } from '../../i18n/nano-biz';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { ApiError, getFeature, isAbort, reverse } from '../../lib/api';
import { datasets } from '../../lib/data';
import { resolved } from '../../lib/settings';
import { download } from '../../lib/share';
import { getBorders, getStatistics, newest } from '../../lib/statistics';
import { asked, RAMPS } from '../analytics/model';
import { type Branch, type Branches, boxesAround, computeBiz, ofUser, onMap, peopleAround, reachOf, ROADS_MOST, SQUARES, townOf } from './biz-data';
import { apart, covers, depot, middle, type Zone } from './biz-math';
import type { BizAsk } from './biz-read';
import { biz, type BizPainted, CLEAN } from './biz-store';
import BizView from './BizView';
import { frameOf } from './day-run';
import { matrixOf, MOST as MATRIX } from './day-roads';
import type { Place } from './facts';
import { boxOf } from './land-data';
import { findAll, type Found, makeFinder } from './own-find';
import { own } from './own-store';
import { measures, timesOf, toCsv } from './own-table';
import { near } from './show';
import { DRAWS, KINDS } from './site-kinds';
import { nameSpot } from './site-name';
import { askSites, round, windowOf } from './site-run';
import { markAll, type Sites } from './site-score';
import { nano } from './store';
import type { Answer, Doing, How } from './turns';

/** Territories and zones beside each other must differ. */
export const COLORS = ['#1c7ed6', '#e8590c', '#2b8a3e', '#ae3ec9', '#f59f00', '#0c8599', '#e03131', '#5c7cfa', '#74b816', '#d6336c'];
const ROWS = 12;
const pointText = ([lon, lat]: LngLat) => `${lat.toFixed(4)}, ${lon.toFixed(4)}`;

const tools = (lang: Language) => {
  const f = makeFormat(lang, t().units);
  const n = (v: number, digits = 0) => num(lang, v, digits);
  return { w: bizDict[lang], f, n, near: (v: number) => n(round(v)), share: (v: number) => `${n(Math.round(v * 100))}\u00A0%` };
};
const placeAt = (name: string, at: LngLat): Place => ({ name, at, class: 'place', bounds: boxOf([at], 900), land: null });

class Plain extends Error {
  constructor(readonly answer: { title: string; text: string }) {
    super(answer.title);
  }
}
type Told = { answer: Answer; painted: BizPainted; frame: LngLat[] };
type Row = { name: string; value: string; at?: LngLat; run?: () => void };

function told(lang: Language, a: { title: string; text: string; rows: Row[]; note: string; how: How; file?: boolean }, painted: Partial<BizPainted>, frame: LngLat[]): Told {
  const { w } = tools(lang);
  const rows = a.rows.map((r) => ({ name: r.name, value: r.value, ...(r.run ? { run: r.run } : r.at && { place: placeAt(r.name, r.at) }) }));
  const csv = () => download(`${w.file}.csv`, toCsv(w.sheet, a.rows.map((r) => [r.name, r.value, r.at ? +r.at[1].toFixed(6) : null, r.at ? +r.at[0].toFixed(6) : null]), lang === 'en' ? ',' : ';'), 'text/csv;charset=utf-8');
  return {
    answer: { title: a.title, text: a.text, rows: rows.slice(0, ROWS), note: a.note, how: a.how, own: a.file ?? false, view: BizView, ...(a.rows.length && { actions: [{ label: w.csv, icon: FileDown, run: csv }] }) },
    painted: { ...CLEAN, ...painted },
    frame,
  };
}

const spotName = async (at: LngLat, lang: Language, dataset: string, town: string, signal: AbortSignal) =>
  reverse(at, lang, dataset, 8, signal).then((h) => nameSpot(h, town, (x) => x)?.name || town || pointText(at), () => town || pointText(at));

/** The zones of the branches as they are asked for, and what is said of them. */
async function zonesOf(list: readonly Branch[], signal: AbortSignal): Promise<{ zones: Zone[]; said: string; warn: string; reach: number }> {
  const { lang, km, minutes, roads } = biz.get();
  const { w, f, n } = tools(lang);
  const circle = (warn: string) => ({ zones: list.map((b): Zone => ({ at: b.at, km })), said: w.zone.circle(f.distance(km * 1000)), warn, reach: km });
  if (!roads) return circle('');
  if (list.length > ROADS_MOST) return circle(w.tooManyRoads(n(ROADS_MOST)));
  const shapes = await reachOf(list, minutes, lang, datasets.get().current!.id, signal);
  if (!shapes) return circle(w.oldRoads);
  const reach = shapes.reduce((m, s, i) => s.reduce((a, p) => p[0]!.reduce((b, c) => Math.max(b, apart(list[i]!.at, c)), a), m), 0);
  return { zones: list.map((b, i): Zone => ({ at: b.at, shape: shapes[i]! })), said: w.zone.roads(f.duration(minutes * 60)), warn: '', reach: Math.max(reach, 0.5) };
}

const ringOf = (at: LngLat, km: number): LngLat[] =>
  Array.from({ length: 48 }, (_, i) => {
    const a = (i * Math.PI) / 24;
    return [at[0] + (Math.sin(a) * km) / (111.195 * Math.cos((at[1] * Math.PI) / 180)), at[1] + (Math.cos(a) * km) / 111.195] as LngLat;
  });
const paintZones = (zones: readonly Zone[], color: (i: number) => string) => zones.flatMap((z, i) => (z.shape ? z.shape.map((rings) => ({ rings, color: color(i) })) : [{ rings: [ringOf(z.at, z.km)], color: color(i) }]));

async function tell(ask: BizAsk, signal: AbortSignal): Promise<Told> {
  const { lang, branches, town, into, which, roads } = biz.get();
  const { w, f, n, near: about, share } = tools(lang);
  const dataset = datasets.get().current!.id;
  const list = branches?.list ?? [];
  const file = branches?.from === 'file';
  const sent = file && (roads ? w.ownRoads : w.own);
  const from = branches?.from === 'net' ? [w.osm] : [];
  const people = async (boxes: readonly Bounds[]) => {
    const p = await peopleAround(boxes, dataset, signal);
    if (!p) throw new Plain(w.wide(n(SQUARES)));
    return p;
  };
  const note = (...more: (string | false | undefined)[]) => [...more, sent, [...from, w.kontur].join(', ') + '.'].filter(Boolean).join(' ');
  const how = (method: string, steps: How['steps'], limits: string): How => ({ sources: [...from, w.kontur].map((name) => ({ name })), method, steps: [{ name: w.how.branches, value: n(list.length) }, ...(steps ?? [])], limits });

  if (ask.do === 'split') {
    const points = ask.by === 'points' || !town ? list : [];
    if (!list.length && !town) throw new Plain(w.who);
    if (ask.by === 'points' && list.length < 2) throw new Plain(list.length ? w.few : w.who);
    const box = town ? windowOf(town) : boxOf(points.map((b) => b.at), 2000);
    const window = asked(box);
    const count = Math.max(2, Math.min(COLORS.length * 2, into, ask.by === 'points' ? list.length : 20));
    const p = ask.by === 'people' ? await people([window]) : null;
    const inside = p?.cells.at.map(([x, y]) => x >= window[0] && x <= window[2] && y >= window[1] && y <= window[3]);
    const items = p ? p.cells.at.flatMap((at, i) => (inside![i] ? [{ at, weight: p.cells.people[i]! }] : [])) : list.map((b) => ({ at: b.at, weight: 1 }));
    if (items.length < 2) throw new Plain(w.few);
    const parts = await computeBiz({ do: 'split', items, n: count, box: window }, signal);
    const has = parts.map((part) => list.filter((b) => covers({ at: b.at, shape: [[part.ring]] }, b.at)).length);
    const said = (v: number) => (p ? w.people(about(v)) : n(v));
    const weights = parts.map((x) => x.weight);
    return told(lang, {
      title: w.a.split(n(parts.length), w.a.by[ask.by]),
      text: w.a.splitText(said(Math.min(...weights)), said(Math.max(...weights))),
      rows: parts.map((x, i) => {
        const at = middle(x.items.length ? x.items.slice(0, 400).map((k) => items[k]!.at) : x.ring);
        return { name: w.a.part(i + 1), value: p ? (list.length ? w.a.partRow(n(has[i]!), about(x.weight)) : w.a.onlyPeople(about(x.weight))) : w.a.partRow(n(x.weight), null), at };
      }),
      note: p ? note() : [file && w.ownOnly, from.join()].filter(Boolean).join(' '),
      how: { ...how(w.how.split, p ? [{ name: w.how.cells, value: n(items.length) }] : [], w.a.splitText(said(Math.min(...weights)), said(Math.max(...weights)))), sources: (p ? [...from, w.kontur] : from).map((name) => ({ name })) },
      file,
    }, { areas: parts.map((x, i) => ({ rings: [x.ring], color: COLORS[i % COLORS.length]! })) }, [[window[0], window[1]], [window[2], window[3]]]);
  }

  if (ask.do === 'depot') {
    if (list.length < 2) throw new Plain(w.few);
    const at = middle(list.map((b) => b.at));
    const mean = list.reduce((s, b) => s + apart(b.at, at), 0) / list.length;
    const name = await spotName(at, lang, dataset, town?.name ?? '', signal);
    if (roads && list.length <= MATRIX) {
      const m = await matrixOf(list.map((b) => b.at), 'car', lang, dataset, signal);
      const all = depot(m.durations, list.map((_, i) => i));
      const best = all[0]!;
      const trips = Math.max(1, list.length - 1 - best.lost) * 2;
      return told(lang, {
        title: w.a.depotRoads(list[best.at]!.name),
        text: [w.a.depotRoadsText(f.duration(best.sum), f.duration(best.sum / trips), name), best.lost && w.a.lost(n(best.lost)) + '.', w.a.depotNot].filter(Boolean).join(' '),
        rows: all.map((x) => ({ name: list[x.at]!.name, value: [w.a.depotRow(f.duration(x.sum)), x.lost && w.a.lost(n(x.lost))].filter(Boolean).join(', '), at: list[x.at]!.at })),
        note: [sent, w.osm + '.'].filter(Boolean).join(' '),
        how: { sources: [{ name: w.osm }], method: w.how.depotRoads, steps: [{ name: w.how.branches, value: n(list.length) }], limits: w.a.depotNot },
        file,
      }, { spots: [list[best.at]!.at] }, [...list.map((b) => b.at), at]);
    }
    const order = list.map((b) => ({ b, km: apart(b.at, at) })).sort((a, b) => a.km - b.km);
    return told(lang, {
      title: w.a.depotAt(name),
      text: [w.a.depotText(f.distance(mean * 1000)), roads && w.depotMany(n(MATRIX)), w.a.depotNot].filter(Boolean).join(' '),
      rows: order.map((x) => ({ name: x.b.name, value: f.distance(x.km * 1000), at: x.b.at })),
      note: [file && w.ownOnly, w.osm + '.'].filter(Boolean).join(' '),
      how: { sources: [{ name: w.osm }], method: w.how.depot, steps: [{ name: w.how.branches, value: n(list.length) }], limits: w.a.depotNot },
      file,
    }, { spots: [at] }, [...list.map((b) => b.at), at]);
  }

  if (ask.do === 'overlap' && list.length < 2) throw new Plain(w.few);
  if (ask.do === 'close' && which === null)
    return told(lang, { ...w.a.closeWhich, rows: list.slice(0, ROWS).map((b, i) => ({ name: b.name, value: '', run: () => changeBiz({ which: i }, 0) })), note: [file && w.ownOnly, from.join()].filter(Boolean).join(' '), how: { sources: from.map((name) => ({ name })) }, file }, {}, list.map((b) => b.at));
  const { zones, said, warn, reach } = await zonesOf(list, signal);
  // Only those who live around the one that closes are asked about.
  const boxes = boxesAround(which === null ? list : [list[which]!], reach);
  const whole = ask.do === 'gaps' ? [town ? windowOf(town) : boxOf(list.map((b) => b.at), Math.max(3000, reach * 1500))] : [];
  const all = await people([...boxes, ...whole]);
  const { squares } = all;
  // The squares are larger than the town: whoever lives beyond it is not a gap.
  const [area] = whole;
  const fit = all.cells.at.flatMap(([x, y], i) => (!area || (x >= area[0] && x <= area[2] && y >= area[1] && y <= area[3]) ? [i] : []));
  const cells = { at: fit.map((i) => all.cells.at[i]!), people: fit.map((i) => all.cells.people[i]!) };
  const ids = fit.map((i) => all.ids[i]!);
  const steps = [{ name: w.how.cells, value: n(cells.at.length) }, { name: w.how.windows, value: n(squares) }];
  const frame = zones.flatMap((z) => (z.shape ? z.shape.flatMap((r) => r[0]!) : ringOf(z.at, z.km))).filter((_, i) => i % 6 === 0);
  const zoneLegend = { color: COLORS[0]!, text: w.legend.zone };

  if (ask.do === 'close' && which !== null) {
    const c = await computeBiz({ do: 'closing', cells, zones, which }, signal);
    const name = list[which]!.name;
    return told(lang, {
      title: c.left ? w.a.close(name, about(c.left)) : w.a.closeNone(name),
      text: [w.a.closeText(w.people(about(c.people)), about(c.kept), said), c.next !== null && c.to[0] && w.a.closeNext(f.distance(c.next * 1000), list[c.to[0].zone]!.name), warn, w.a.closeNot].filter(Boolean).join(' '),
      rows: c.to.map((x) => ({ name: list[x.zone]!.name, value: w.people(about(x.people)), at: list[x.zone]!.at })),
      note: note(), how: how(w.how.zones, steps, w.a.closeNot), file,
    }, {
      areas: paintZones(zones, (i) => (i === which ? '#868e96' : COLORS[0]!)),
      cells: { ids: c.cells.map((i) => ids[i]!), colors: c.cells.map(() => '#e03131') },
      spots: [list[which]!.at], legend: [zoneLegend, { color: '#e03131', text: w.legend.left }],
    }, [...ringOf(list[which]!.at, reach * 1.6)]);
  }

  const { reached: r, gaps } = await computeBiz({ do: 'reached', cells, zones, gaps: ask.do === 'gaps' ? Math.min(3, reach) : null }, signal);
  if (ask.do === 'zones')
    return told(lang, {
      title: w.a.zones(n(list.length), about(r.covered)),
      text: [w.a.zonesText(said, about(r.twice)), warn].filter(Boolean).join(' '),
      rows: r.each.map((e, i) => ({ name: list[i]!.name, value: w.a.zoneRow(about(e.people), about(e.alone)), at: list[i]!.at, n: e.people })).sort((a, b) => b.n - a.n),
      note: note(), how: how(w.how.zones, steps, said), file,
    }, { areas: paintZones(zones, () => COLORS[0]!), legend: [zoneLegend] }, frame);
  if (ask.do === 'overlap') {
    if (!r.pairs.length) throw new Plain({ title: w.a.overlapNone.title, text: [w.a.overlapNone.text, warn].filter(Boolean).join(' ') });
    const top = r.pairs[0]!;
    const both = new Set(r.pairs.flatMap((p) => [p.a, p.b]));
    return told(lang, {
      title: w.a.overlap(about(r.twice)),
      text: [w.a.overlapText(list[top.a]!.name, list[top.b]!.name, about(top.people), said), warn, w.a.overlapNot].filter(Boolean).join(' '),
      rows: r.pairs.map((p) => ({ name: `${list[p.a]!.name} — ${list[p.b]!.name}`, value: w.a.pairRow(about(p.people), share(p.people / Math.max(1, Math.min(r.each[p.a]!.people, r.each[p.b]!.people)))), at: [(list[p.a]!.at[0] + list[p.b]!.at[0]) / 2, (list[p.a]!.at[1] + list[p.b]!.at[1]) / 2] as LngLat })),
      note: note(), how: how(w.how.zones, steps, w.a.overlapNot), file,
    }, { areas: paintZones(zones, (i) => (both.has(i) ? '#e8590c' : COLORS[0]!)), legend: [zoneLegend] }, frame);
  }
  const left = r.all - r.covered;
  if (!gaps.length || left < 100) throw new Plain(w.a.gapsNone);
  const names = await Promise.all(gaps.map((g) => spotName(g.at, lang, dataset, town?.name ?? '', signal)));
  const free = cells.at.map((_, i) => i).filter((i) => !r.times[i]).sort((a, b) => cells.people[b]! - cells.people[a]!).slice(0, 15_000);
  const ramp = [...RAMPS[resolved.get().theme]];
  const color = (v: number) => ramp[Math.min(ramp.length - 1, Math.floor(Math.log10(Math.max(1, v)) * 1.8))]!;
  return told(lang, {
    title: w.a.gaps(about(left), share(left / r.all)),
    text: [w.a.gapsText(said, names[0]!, w.people(about(gaps[0]!.people))), warn].filter(Boolean).join(' '),
    rows: gaps.map((g, i) => ({ name: names[i]!, value: w.a.gapRow(about(g.people)), at: g.at })),
    note: note(), how: how(`${w.how.zones} ${w.how.gaps}`, steps, said), file,
  }, { areas: paintZones(zones, () => COLORS[0]!), cells: { ids: free.map((i) => ids[i]!), colors: free.map((i) => color(cells.people[i]!)) }, spots: gaps.map((g) => g.at), legend: [zoneLegend, { color: ramp[3]!, text: w.legend.gap }] }, [...list.map((b) => b.at), ...gaps.map((g) => g.at)]);
}

function failed(e: unknown, lang: Language): Answer {
  const { w } = tools(lang);
  if (e instanceof Plain) return { ...e.answer, view: BizView };
  if (e instanceof ApiError) return { ...(e.code === 'no_population_data' ? w.noPeople : w.busy), view: BizView };
  throw e;
}

let again: AbortController | null = null;
let waiting: ReturnType<typeof setTimeout> | undefined;
export function leaveBiz() {
  clearTimeout(waiting);
  again?.abort();
}
/** Counted anew after another radius, along roads, or for another branch. */
export function changeBiz(patch: Partial<Pick<ReturnType<typeof biz.get>, 'km' | 'minutes' | 'roads' | 'into' | 'which'>>, ms = 400) {
  leaveBiz();
  const mine = (again = new AbortController());
  biz.set({ ...patch, counting: true });
  waiting = setTimeout(() => {
    const { ask, lang } = biz.get();
    void tell(ask!, mine.signal)
      .then((x) => ({ answer: x.answer, painted: x.painted }), (e: unknown) => {
        if (mine.signal.aborted || isAbort(e)) throw e;
        return { answer: failed(e, lang), painted: CLEAN };
      })
      .then((x) => {
        if (mine.signal.aborted || nano.get().answer?.view !== BizView) return;
        biz.set({ painted: x.painted });
        nano.set({ answer: x.answer });
      })
      .catch((e: unknown) => !isAbort(e) && console.error(e))
      .finally(() => again === mine && biz.set({ counting: false }));
  }, ms);
}

/* ---- those that are answered once ---- */

async function rivals(ask: Extract<BizAsk, { do: 'rivals' }>, town: Place, d: Doing): Promise<Told> {
  const { w, f, n } = tools(d.lang);
  const dataset = datasets.get().current!.id;
  const { list, cut } = await onMap(ask.net, ask.net ? null : KINDS[ask.kind!].rivals, windowOf(town), dataset, d.signal);
  const called = ask.net ?? KINDS[ask.kind!].many[d.lang];
  if (!list.length) throw new Plain(w.noNet(called, town.name));
  const mine = (await ofUser(town).catch(() => null))?.list ?? [];
  const KM = 1;
  const far = list.map((b) => ({ b, km: mine.reduce((m, x) => Math.min(m, apart(x.at, b.at)), Infinity) })).sort((a, b) => a.km - b.km);
  const beside = far.filter((x) => x.km <= KM).length;
  const streets = await Promise.all(far.slice(0, ROWS).map((x) => spotName(x.b.at, d.lang, dataset, town.name, d.signal)));
  biz.set({ branches: mine.length ? { from: 'saved', list: mine, cut: false } : null });
  return told(d.lang, {
    title: w.a.rivals(called, town.name, n(list.length)),
    text: [mine.length && w.a.rivalsText(n(beside), f.distance(KM * 1000)), cut && w.a.rivalsCut, w.a.rivalsNot].filter(Boolean).join(' '),
    rows: far.map((x, i) => ({ name: [x.b.name || ask.net, streets[i]].filter(Boolean).join(', ') || called, value: Number.isFinite(x.km) ? w.a.toMine(f.distance(x.km * 1000)) : '', at: x.b.at })),
    note: w.osm + '.', how: { sources: [{ name: w.osm }], method: w.a.rivalsNot, limits: w.a.rivalsNot }, file: mine.length > 0 && !!own.get().table,
  }, { rivals: list.map((b) => b.at), legend: [{ color: '#e03131', text: ask.net ?? w.legend.rivals }, ...(mine.length ? [{ color: COLORS[0]!, text: w.legend.mine }] : [])] }, list.map((b) => b.at));
}

const within = ([w, s, e, north]: Bounds, [x, y]: LngLat) => x >= w && x <= e && y >= s && y <= north;
/** Without a kind only the people near are compared. */
const NEAR = 700;
async function compare(ask: Extract<BizAsk, { do: 'compare' }>, d: Doing): Promise<Told> {
  const { w, f, n, near: about } = tools(d.lang);
  const dataset = datasets.get().current!.id;
  let list: Branch[] = [];
  let file = false;
  const lost: string[] = [];
  const rough: string[] = [];
  if (ask.places.length > 1) {
    const town = await townOf(ask.town, d, dataset).catch(() => null);
    const here = town && town !== 'unknown' ? town.name : '';
    const finder = makeFinder(d.lang, dataset, d.signal);
    const wanted = ask.places.slice(0, 20).map((p) => ({ key: p, address: { address: p, city: p.includes(',') ? '' : here, country: '' } }));
    const found = new Map<string, Found>();
    await findAll(wanted, finder, (key, x) => found.set(key, x));
    for (const { key: name } of wanted) {
      const at = found.get(name);
      // The same street is in the next town too.
      const other = !!at?.at && !name.includes(',') && !!town && town !== 'unknown' && (town.bounds ? !within(town.bounds, at.at) : apart(town.at, at.at) > 20);
      if (!at?.at || other) {
        lost.push(name);
        continue;
      }
      if (at.sure === 'rough') rough.push(name);
      list.push({ name, at: at.at });
    }
  } else {
    const mine = own.get().table ? await ofUser(null) : null;
    list = mine?.list.slice(0, 30) ?? [];
    file = list.length > 0;
  }
  if (list.length < 2) throw new Plain({ title: w.a.compareNeed.title, text: [lost.length && w.a.lostPlaces(lost.join('; ')), w.a.compareNeed.text].filter(Boolean).join(' ') });
  const kind = ask.kind && KINDS[ask.kind];
  const radius = kind?.radius ?? NEAR;
  const groups = kind ? [{ id: 'rivals', layers: kind.rivals }, ...kind.draws.map((x) => ({ id: x, layers: DRAWS[x] }))] : [{ id: 'stops', layers: DRAWS.stops }, { id: 'shops', layers: DRAWS.shops }];
  /** One window for the addresses of one town: marks are only alike inside it. */
  const windows: { box: Bounds; of: number[] }[] = [];
  list.forEach((b, i) => {
    const fit = windows.find((x) => apart([(x.box[0] + x.box[2]) / 2, (x.box[1] + x.box[3]) / 2], b.at) < 20);
    if (fit) fit.of.push(i);
    else windows.push({ box: asked(boxOf([[Math.round(b.at[0] * 10) / 10, Math.round(b.at[1] * 10) / 10]], 30_000)), of: [i] });
  });
  const results: { b: Branch; score: number; people: number; rivals: number | null }[] = [];
  const cells = await Promise.all(windows.slice(0, 6).map((x) => askSites({ dataset, bbox: x.box, radius, groups }, d.signal)));
  // All towns are marked together: the best place of a small one is not the best of all.
  const every: Sites = { ...cells[0]!, centres: cells.flatMap((s) => s.centres), own: cells.flatMap((s) => s.own), people: cells.flatMap((s) => s.people), counts: Object.fromEntries(groups.map((g) => [g.id, cells.flatMap((s) => s.counts[g.id] ?? [])])) };
  const marks = markAll(every, kind?.weights ?? [70, 0, 30], kind?.draws ?? ['stops', 'shops']);
  let before = 0;
  windows.slice(0, 6).forEach((x, k) => {
    const s = cells[k]!;
    const from = before;
    before += s.centres.length;
    for (const i of x.of) {
      let [best, m] = [-1, 1.5];
      s.centres.forEach((c, j) => {
        const km = apart(c, list[i]!.at);
        if (km < m) [best, m] = [j, km];
      });
      results.push({ b: list[i]!, score: best < 0 ? 0 : marks.score[from + best] ?? 0, people: best < 0 ? 0 : s.people[best]!, rivals: kind ? (best < 0 ? 0 : s.counts.rivals![best]!) : null });
    }
  });
  results.sort((a, b) => b.score - a.score);
  const [first, second] = results;
  if (!first || !second) throw new Plain(w.a.compareNeed);
  return told(d.lang, {
    title: w.a.compare(first.b.name),
    text: [w.a.compareText(w.people(about(first.people)), first.rivals === null ? null : n(first.rivals), f.distance(radius)), first.score - second.score < 5 && w.a.equal, lost.length && w.a.lostPlaces(lost.join('; ')), rough.length && w.a.rough(rough.join('; ')), w.a.compareNot].filter(Boolean).join(' '),
    rows: results.map((x) => ({ name: x.b.name, value: w.a.compareRow(n(x.score), about(x.people), x.rivals === null ? null : n(x.rivals)), at: x.b.at })),
    note: [file && w.own, `${w.osm}, ${w.kontur}.`].filter(Boolean).join(' '),
    how: { sources: [{ name: w.osm }, { name: w.kontur }], method: w.how.compare, steps: [{ name: w.how.weights, value: (kind?.weights ?? [70, 0, 30]).join(' / ') }], limits: w.a.compareNot },
    file,
  }, { spots: results.map((x) => x.b.at) }, results.map((x) => x.b.at));
}

const SOURCE = 'national-statistics';
async function sales(d: Doing): Promise<Told> {
  const { w, n } = tools(d.lang);
  const dataset = datasets.get().current!.id;
  const { table, spots, value } = own.get();
  if (!table) throw new Plain(w.a.salesNeed);
  const numbers = measures(table);
  const words = d.text.toLowerCase().match(/\p{L}{4,}/gu) ?? [];
  const column = numbers.find((c) => words.some((x) => table.columns[c]!.label.toLowerCase().includes(x.slice(0, Math.max(4, x.length - 2))))) ?? (value !== null && numbers.includes(value) ? value : numbers.find((c) => table.columns[c]!.kind === 'number'));
  if (column === undefined) throw new Plain(w.a.salesNoColumn);
  const [s, borders] = await Promise.all([getStatistics(SOURCE, dataset, d.signal), getBorders(SOURCE, dataset, d.signal)]).catch((e: unknown) => {
    if (isAbort(e)) throw e;
    throw new Plain(w.a.salesNowhere);
  });
  const units = s.units.filter((u) => (u.level === 'district' || u.level === 'city') && borders[u.code]);
  const boxes = units.map((u) => boxOf(borders[u.code]!.flatMap((p) => p[0]!), 0));
  const sums = new Map<number, { sum: number; n: number }>();
  let off = 0;
  table.values.forEach((row, i) => {
    const v = row[column];
    if (v == null) return;
    const at = spots[i]?.at;
    const k = at ? units.findIndex((u, j) => at[0] >= boxes[j]![0] && at[0] <= boxes[j]![2] && at[1] >= boxes[j]![1] && at[1] <= boxes[j]![3] && covers({ at, shape: borders[u.code]! }, at)) : -1;
    if (k < 0) return void off++;
    const old = sums.get(k) ?? { sum: 0, n: 0 };
    sums.set(k, { sum: old.sum + v, n: old.n + 1 });
  });
  if (!sums.size) throw new Plain(w.a.salesNowhere);
  const population = s.indicators.find((i) => i.id === 'population');
  const c = table.columns[column]!;
  const money = (v: number, digits = 0) => `${n(v, digits)}${c.unit ? `\u00A0${c.unit}` : ''}`;
  const rows = [...sums].map(([k, x]) => {
    const u = units[k]!;
    const p = population && newest(u, population);
    return { u, ...x, year: p?.year ?? null, each: p && p.value > 0 ? x.sum / p.value : null };
  }).sort((a, b) => (b.each ?? -1) - (a.each ?? -1) || b.sum - a.sum);
  // "млн ₸" is what the column is in; for one person that would be nothing.
  const unit = c.unit.split('\u00A0').filter((x) => x && timesOf(x) === null).join('\u00A0');
  const small = (v: number) => {
    const each = v * c.scale;
    return `${n(each, each < 10 ? 2 : each < 100 ? 1 : 0)}${unit ? `\u00A0${unit}` : ''}`;
  };
  const called = (u: (typeof rows)[number]['u']) => u.names[d.lang] ?? u.code;
  const first = rows[0]!;
  const most = Math.max(...rows.map((r) => r.each ?? 0), 1e-9);
  const ramp = RAMPS[resolved.get().theme];
  const years = [...new Set(rows.map((r) => r.year).filter((y) => y !== null))].sort();
  const whole = rows.reduce((x, r) => x + r.sum, 0);
  biz.set({ branches: await ofUser(null) });
  return told(d.lang, {
    title: first.each === null ? `${called(first.u)}: ${money(first.sum)}` : w.a.sales(called(first.u), small(first.each)),
    text: [w.a.salesText(c.label, n(rows.length), money(whole)), off && w.a.outside(n(off)), w.a.salesNot].filter(Boolean).join(' '),
    rows: rows.map((r) => ({ name: called(r.u), value: w.a.salesRow(money(r.sum), r.each === null ? '—' : small(r.each), n(r.n)), at: r.u.at })),
    note: `${w.ownOnly} ${w.bureau}${years.length ? `, ${years.join(', ')}` : ''}.`,
    how: { sources: [{ name: w.bureau, ...(years.length && { at: String(years.at(-1)) }) }], method: w.how.sales, steps: rows.slice(0, 5).map((r) => ({ name: called(r.u), value: `${money(r.sum)}${r.each === null ? '' : ` = ${small(r.each)}`}` })), limits: w.a.salesNot },
    file: true,
  }, { areas: rows.flatMap((r) => borders[r.u.code]!.map((rings) => ({ rings, color: ramp[Math.min(ramp.length - 1, Math.floor(((r.each ?? 0) / most) * (ramp.length - 0.01)))]! }))) }, rows.flatMap((r) => { const b = boxes[units.indexOf(r.u)]!; return [[b[0], b[1]], [b[2], b[3]]] as LngLat[]; }));
}

async function branchesFor(ask: BizAsk, town: Place | null, d: Doing): Promise<Branches | null> {
  if (!ask.net) return ofUser(town);
  const { w } = tools(d.lang);
  if (!town) throw new Plain(w.town);
  const { list, cut } = await onMap(ask.net, null, windowOf(town), datasets.get().current!.id, d.signal);
  if (!list.length) throw new Plain(w.noNet(ask.net, town.name));
  // Branches of a chain have one name: the street tells them apart.
  const named = await Promise.all(list.slice(0, 60).map(async (b) => {
    const card = await getFeature(datasets.get().current!.id, b.id, d.lang, b.at, d.signal).catch(() => null);
    const street = /\d/.test(card?.address ?? '') ? card!.address!.split(',').slice(0, 2).join(',').trim() : await spotName(b.at, d.lang, datasets.get().current!.id, town.name, d.signal);
    return { name: street ? `${b.name || ask.net}, ${street}` : b.name || ask.net!, at: b.at };
  }));
  return { from: 'net', list: [...named, ...list.slice(60).map((b) => ({ name: b.name || ask.net!, at: b.at }))].slice(0, 500), cut };
}

const same = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();

export async function carry(d: Doing, ask: BizAsk) {
  leaveBiz();
  const w = bizDict[d.lang];
  const dataset = datasets.get().current;
  biz.set({ ask, lang: d.lang, branches: null, town: null, km: Math.min(30, Math.max(0.2, ask.km ?? 1.5)), minutes: Math.min(60, Math.max(1, ask.minutes ?? 10)), roads: false, into: ask.do === 'split' ? (ask.into ?? 3) : 3, which: null, painted: CLEAN, counting: false });
  await d.tour([], null);
  nano.set({ phase: 'looking' });
  if (!dataset) return d.answer(w.busy);
  let out: Told;
  try {
    const needsTown = ask.do === 'rivals' || !!ask.net || !!ask.town;
    const people = ask.do === 'split' && ask.by === 'people';
    const found = needsTown || people ? await townOf(ask.town, d, dataset.id) : null;
    if (d.signal.aborted) return;
    if (found === 'unknown') throw new Plain(w.notFound(ask.town!));
    if (ask.do === 'compare') out = await compare(ask, d);
    else if (ask.do === 'sales') out = await sales(d);
    else if (ask.do === 'rivals') {
      if (!found) throw new Plain(w.town);
      if (!ask.net && !ask.kind) throw new Plain(w.who);
      out = await rivals(ask, found, d);
    } else {
      const branches = await branchesFor(ask, found, d);
      if (d.signal.aborted) return;
      if (!branches && !(ask.do === 'split' && ask.by === 'people' && found)) throw new Plain(w.who);
      // Coordinates of a file go nowhere until that is pressed.
      const roads = ask.roads || ask.do === 'depot' ? branches?.from !== 'file' : false;
      let which: number | null = null;
      if (ask.do === 'close' && ask.which && branches) {
        const q = same(ask.which);
        const i = branches.list.findIndex((b) => same(b.name) === q);
        const near = i < 0 ? branches.list.findIndex((b) => same(b.name).includes(q)) : i;
        which = near < 0 ? null : near;
      }
      biz.set({ branches, town: found, roads, which });
      out = await tell(ask, d.signal);
    }
  } catch (e) {
    if (d.signal.aborted || isAbort(e)) return;
    return d.answer(failed(e, d.lang));
  }
  if (d.signal.aborted) return;
  biz.set({ painted: out.painted });
  d.answer(out.answer);
  nano.set({ phase: 'show', there: true });
  await new Promise((r) => setTimeout(r, 250));
  const shot = !d.signal.aborted && out.frame.length && frameOf(out.frame);
  if (!shot) return;
  await d.map.play([{ ...shot, zoom: Math.min(shot.zoom!, 14), center: near(shot.center!, d.map.camera().center[0]), pitch: 0, ms: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 1800 }]).done;
}
