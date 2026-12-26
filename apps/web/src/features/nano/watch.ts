import type { Language, LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { Bell, Binoculars, List } from 'lucide-react';
import { num } from '../../i18n/plural';
import { mineDict } from '../../i18n/nano-mine';
import { watchDict } from '../../i18n/nano-watch';
import { ApiError } from '../../lib/api';
import type { FeatureCollection } from '../../lib/geofiles';
import { canEditLayers, session } from '../../lib/session';
import { crossesDateLine, deleteWatch, type Level, saveWatch } from '../command/model';
import { addLayer, layers } from '../places/layers';
import { find } from './facts';
import { objectsFor } from './mine';
import { AROUND, type Hazard, HAZARDS, whatIsKnown } from './mine-events';
import { away } from './mine-geo';
import { dataset } from './mine-objects';
import { farOf } from './mine-words';
import { townNamed } from './own-find';
import { nano } from './store';
import type { Answer, Doing } from './turns';
import type { WatchAsk } from './watch-read';
import { addWatching, dropWatching, forget, MOST_POINTS, MOST_WATCHES, setNotify, watch, type Watching } from './watch-store';
import WatchList from './WatchList';

/** The server takes no more for a layer, km. */
const MOST_KM = 500;
const say = (answer: Answer) => nano.get().open && nano.set({ answer, phase: 'done', problem: null });

/** The least strength the server can be told: its sources have three levels each. */
const levelOf = (h: Hazard, magnitude: number | null): { level: Level; from: number | null } => {
  if (h === 'air') return { level: 'warning', from: null };
  if (h !== 'quakes') return { level: 'info', from: null };
  const m = magnitude ?? 4.5;
  return m >= 6 ? { level: 'critical', from: 6 } : m >= 4.5 ? { level: 'warning', from: 4.5 } : { level: 'info', from: null };
};
const circle = (at: LngLat, km: number): LngLat[] => Array.from({ length: 64 }, (_, i) => away(at, km, i * 5.625));

interface Target {
  name: string;
  points: LngLat[];
  names: string[];
  /** One place, not objects of the user. */
  place: boolean;
  /** An area has more points than names: only a server can look around it. */
  data: FeatureCollection;
}

async function targetOf(ask: Extract<WatchAsk, { do: 'start' }>, d: Doing): Promise<Target | Answer> {
  const { lang, signal } = d;
  const w = watchDict[lang];
  if (ask.own) {
    const got = await objectsFor(ask.own, d.text, lang);
    if ('answer' in got) return got.answer;
    const o = got.objects;
    const many = o.of.length > o.list.length;
    return {
      name: o.from === 'file' ? got.said || mineDict[lang].objects(o.list.length) : w.saved,
      points: many ? [...o.points] : o.list.map((x) => x.at), names: many ? o.of.map((i) => o.list[i]!.name) : o.list.map((x) => x.name), place: false,
      data: { type: 'FeatureCollection', features: o.points.map((p, i) => ({ type: 'Feature', properties: { name: o.list[o.of[i]!]!.name }, geometry: { type: 'Point', coordinates: p } })) },
    };
  }
  if (!ask.place) return { title: w.where, text: w.whereText };
  const id = dataset();
  const at = (id && (await townNamed(ask.place, [], lang, id, signal))) || (await find(ask.place, lang, null, signal));
  if (!at) return { title: w.noPlace(ask.place), text: w.noPlaceText };
  return { name: at.name, points: [at.at], names: [at.name], place: true, data: { type: 'FeatureCollection', features: [] } };
}

async function offer(ask: Extract<WatchAsk, { do: 'start' }>, d: Doing) {
  const { lang } = d;
  const w = watchDict[lang];
  const target = await targetOf(ask, d);
  if (d.signal.aborted) return;
  if ('title' in target) return d.answer(target);
  const hazards = ask.hazards.length ? ask.hazards : [...HAZARDS];
  const { known } = await whatIsKnown(hazards, d.signal);
  const missing = hazards.filter((h) => !known.includes(h));
  const count = w.objects(new Set(target.names).size);
  const { user } = session.get();
  const rings = target.place ? hazards.map((h) => circle(target.points[0]!, ask.km ?? AROUND[h].km)) : [];
  // The server cannot take a circle over the 180th meridian or a pole.
  const server = canEditLayers(user) && layers.get().remote && !rings.some((r) => crossesDateLine(r) || r.some((p) => Math.abs(p[1]) > 84));
  const rules = (there: boolean) =>
    hazards.map((h) => {
      const km = ask.km ?? AROUND[h].km;
      const from = h !== 'quakes' ? null : there ? levelOf(h, ask.magnitude).from : (ask.magnitude ?? 4.5);
      return w.rule(w.what[h], farOf(lang, there && !target.place ? Math.min(MOST_KM, km) : km), from === null ? '' : num(lang, from, 1));
    }).join(', ');
  const base = { name: target.name, hazards, km: ask.km, magnitude: ask.magnitude };

  const local = () => {
    if (watch.get().list.filter((x) => !x.rules.length).length >= MOST_WATCHES) return void toast(w.tooMany, { tone: 'error' });
    if (target.points.length > MOST_POINTS) return void toast(w.full(num(lang, MOST_POINTS)), { tone: 'error' });
    const round = (p: LngLat): LngLat => [+p[0].toFixed(5), +p[1].toFixed(5)];
    if (!addWatching({ ...base, rules: [], layer: null, points: target.points.map(round), names: target.names })) return void toast(w.noRoom, { tone: 'error' });
    say(started(target.name, w.here, lang));
  };
  let busy = false;
  const remote = async () => {
    if (busy) return;
    busy = true;
    const made: string[] = [];
    try {
      const layer = target.place ? null : await addLayer(target.name, target.data, undefined, { role: 'editor', users: [user!.id] });
      for (const [i, h] of hazards.entries()) {
        const km = ask.km ?? AROUND[h].km;
        const r = (await saveWatch(null, { name: `${target.name}: ${w.what[h]}`.slice(0, 120), kinds: [AROUND[h].kind], severity: levelOf(h, ask.magnitude).level, area: layer ? { layer: layer.id, radius_km: Math.min(MOST_KM, km) } : { polygon: rings[i]! } })) as { id: string };
        made.push(r.id);
      }
      const kept = { ...base, rules: made, layer: layer?.id ?? null, points: target.place ? target.points : [], names: target.place ? target.names : [] };
      // Without room in the browser the server still watches; only the messages of this page are lost.
      if (!addWatching(kept)) toast(w.noRoom, { tone: 'error' });
      say(started(target.name, w.server, lang));
    } catch (e) {
      // Half of the rules would be a watch that nobody asked for.
      await Promise.allSettled(made.map((id) => deleteWatch(id)));
      toast(e instanceof ApiError && e.status === 403 ? w.forbidden : w.failed, { tone: 'error' });
    }
    busy = false;
  };

  const clamped = server && !target.place && hazards.some((h) => (ask.km ?? AROUND[h].km) > MOST_KM);
  d.answer({
    title: w.title(target.name),
    text: [w.will(rules(server)), missing.length > 0 && w.noSource(missing.map((h) => w.what[h]).join(', ')), ...(server ? [w.server, target.place ? w.serverPlace : w.serverSends(count), clamped && w.clamped] : [w.here, target.place ? w.herePlace : w.hereKeeps(count)])].filter(Boolean).join(' '),
    own: !target.place,
    actions: server ? [{ label: w.save, icon: Binoculars, run: () => void remote() }, { label: w.onlyHere, icon: Bell, run: local }] : [{ label: w.start, icon: Binoculars, run: local }],
  });
}

function started(name: string, how: string, lang: Language): Answer {
  const w = watchDict[lang];
  const can = 'Notification' in window && Notification.permission !== 'denied' && !(Notification.permission === 'granted' && watch.get().notify);
  return {
    title: w.started(name),
    text: `${how} ${w.startedText}`,
    own: true,
    actions: [
      ...(can ? [{ label: w.notify, icon: Bell, run: () => void askToNotify(lang) }] : []),
      { label: w.open, icon: List, run: () => say(listOf(lang)) },
    ],
  };
}
async function askToNotify(lang: Language) {
  const yes = (await Notification.requestPermission()) === 'granted';
  setNotify(yes);
  toast(yes ? watchDict[lang].notified : watchDict[lang].refused);
}

function listOf(lang: Language, stop = false): Answer {
  const w = watchDict[lang];
  const none = !watch.get().list.length && !canEditLayers(session.get().user);
  return none ? { title: w.empty, text: w.emptyText } : { title: stop ? w.which : w.list, text: stop ? w.whichText : '', own: true, view: WatchList };
}

/** Takes a watch away, here and on the server. Throws when the server does not let it. */
export async function stopWatching(x: Watching) {
  const gone = await Promise.allSettled(x.rules.map((id) => deleteWatch(id)));
  const bad = gone.find((g): g is PromiseRejectedResult => g.status === 'rejected' && !(g.reason instanceof ApiError && g.reason.status === 404));
  if (bad) throw bad.reason;
  dropWatching(x.id);
  forget();
}

export async function carryWatch(ask: WatchAsk, d: Doing) {
  if (ask.do === 'start') return offer(ask, d);
  const w = watchDict[d.lang];
  if (ask.do === 'list') return d.answer(listOf(d.lang));
  const { list } = watch.get();
  // "За Алматы", "Карагандой": the ending is not the name.
  const stem = ask.name.toLowerCase().slice(0, Math.max(4, ask.name.length - 3));
  const mine = ask.name ? list.filter((x) => x.name.toLowerCase().startsWith(stem)) : list;
  if (!list.length || mine.length !== 1) return d.answer(listOf(d.lang, list.length > 0));
  try {
    await stopWatching(mine[0]!);
  } catch {
    return d.answer({ title: w.failed, text: '' });
  }
  d.answer({ title: w.removed(mine[0]!.name), text: mine[0]!.layer ? w.removedText : '', own: true });
}
