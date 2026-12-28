import type { Language, LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { ArrowLeft, Layers, LocateFixed, MapPin, Route } from 'lucide-react';
import { selfDict } from '../../i18n/nano-self';
import { viewDict } from '../../i18n/view';
import { type CatalogLayer, isBase, nameOf } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { exact } from '../../lib/freshness';
import { go, MAX_LAYERS, nav, SKY_OF } from '../../lib/nav';
import { chooseStyle, settings } from '../../lib/settings';
import { mapState } from '../../map/controller';
import { locate, whereAmI } from '../../map/me';
import { catalogStore, countOn, isOn, withChoice } from '../layers/store';
import { addPlace, places, type Place as Saved, removePlaceQuietly, updatePlace } from '../places/store';
import { modelsOf } from '../weather/store';
import { placeOf } from './answers';
import { find, type Place } from './facts';
import { roleOfName, spot } from './names';
import { equals, EVENTS, EVERYTHING, flyingIn, type Found, layersNamed } from './self-layers';
import { lookOf, type SelfAsk, type Switch } from './self-read';
import { layersOf, show } from './show';
import { nano, prior } from './store';
import type { Answer, Doing, How } from './turns';
import { did, undoLast } from './undo';

const point = (name: string, at: LngLat): Place => ({ name, at, class: 'place', bounds: null, land: null });
const where = ([lon, lat]: LngLat) => `${lat.toFixed(5)}, ${lon.toFixed(5)}`;

export async function carrySelf(ask: SelfAsk, d: Doing): Promise<void> {
  const say = selfDict[d.lang];
  switch (ask.do) {
    case 'keep': return keepPlace(ask.name, ask.what, d);
    case 'forget': return forgetPlace(ask.name, d);
    case 'memory': return d.answer(memory(d.lang));
    case 'way': return way(ask.to, d);
    case 'nowhere': return d.answer({ title: say.nowhere(say.role[ask.role]), text: say.nowhereText(say.role[ask.role]), own: true });
    case 'switch': return switchAll(ask.list, d);
    case 'many': return d.steps(ask.list);
    case 'why': return d.answer(whyOf(d.lang));
    case 'undo': return undo(d);
    case 'offline': return offline(ask.place, d);
    case 'commands': return (await import('./self-commands')).answerCommands(d);
    case 'command': return (await import('./self-commands')).runCommand(ask.name, d);
    case 'teach': return (await import('./self-commands')).teach(ask.name, ask.list, d);
  }
}

// ------------------------------------------------------------------ memory --

/** From here on a place is seen well enough to be meant by "this place". */
const NEAR = 11;
/** What "this place" is: what was shown last, what is chosen on the map, or the middle of a map that is near enough. */
function hereOf(d: Doing): LngLat | null {
  const { stops, index } = prior.state;
  const shown = stops[index]?.place ?? d.last?.places.at(-1);
  const { center, zoom } = d.map.camera();
  // The map may have been moved since; then what is seen now is meant.
  const seen = shown && !shown.land && !shown.wide && !shown.bounds && Math.hypot(shown.at[0] - center[0], shown.at[1] - center[1]) < 0.02;
  return seen ? shown.at : (nav.get().here ?? (zoom >= NEAR ? [center[0], center[1]] : null));
}
const same = (a: string, b: string) => a.toLowerCase().replace(/ё/g, 'е') === b.toLowerCase().replace(/ё/g, 'е');
const placeCalled = (name: string): Saved | undefined => {
  const role = roleOfName(name);
  const items = places.get().items ?? [];
  return items.find((p) => same(p.name, name)) ?? (role ? items.find((p) => roleOfName(p.name) === role) : undefined);
};
async function keepPlace(name: string, what: string | null, d: Doing) {
  const say = selfDict[d.lang];
  const found = what === null ? null : await find(what, d.lang, null, d.signal);
  if (d.signal.aborted) return;
  if (what !== null && !found) return d.answer({ title: say.notFound(what), text: say.notFoundText, own: true });
  const at = found ? found.at : hereOf(d);
  if (!at) return d.answer({ title: say.far, text: say.farText, own: true });
  const old = placeCalled(name);
  const position: LngLat = [+at[0].toFixed(6), +at[1].toFixed(6)];
  try {
    if (old) {
      const { id, ...was } = old;
      await updatePlace(id, { ...was, position });
      did({ what: say.moved(old.name), undo: () => updatePlace(id, was) });
    } else {
      await addPlace({ name, note: what ?? '', position, color: 'amber' });
      did({
        what: say.kept(name),
        async undo() {
          const made = placeCalled(name);
          if (made) await removePlaceQuietly(made);
        },
      });
    }
  } catch {
    return d.answer({ title: say.notKept, text: '', own: true });
  }
  const called = old?.name ?? name;
  d.answer({
    title: old ? say.moved(called) : say.kept(called),
    text: say.keptText(places.get().remote),
    rows: [{ name: found?.name ?? called, value: where(position), place: point(called, position) }],
    own: true,
    actions: [
      { label: say.try(called), icon: Route, run: () => void show(say.sayWay(called)) },
      { label: say.openPlaces, icon: MapPin, run: () => go({ panel: 'places' }) },
    ],
  });
}
async function forgetPlace(name: string, d: Doing) {
  const say = selfDict[d.lang];
  const old = placeCalled(name);
  if (!old) return d.answer({ title: say.noSuch(name), text: say.noSuchText, rows: memory(d.lang).rows, own: true });
  const { id: _, ...draft } = old;
  try {
    await removePlaceQuietly(old);
  } catch {
    return d.answer({ title: say.notKept, text: '', own: true });
  }
  did({ what: say.forgot(old.name), undo: () => addPlace(draft) });
  d.answer({ title: say.forgot(old.name), text: say.forgotText, own: true });
}
function memory(lang: Language): Answer {
  const say = selfDict[lang];
  const items = places.get().items ?? [];
  if (!items.length) return { title: say.memoryEmpty, text: say.memoryHow, own: true };
  return { title: say.memory, text: say.memoryText, rows: items.slice(0, 50).map((p) => ({ name: p.name, value: where(p.position), place: point(p.name, p.position) })), own: true, actions: [{ label: say.openPlaces, icon: MapPin, run: () => go({ panel: 'places' }) }] };
}

// ---------------------------------------------------------------- the way home --

/** Nobody has said where the way begins: from the device when its position is known already, otherwise it is asked. */
async function way(name: string, d: Doing) {
  const say = selfDict[d.lang];
  const saved = placeCalled(name);
  if (!saved) return d.answer({ title: say.noSuch(name), text: say.noSuchText, own: true });
  const to = point(saved.name, saved.position);
  const me = whereAmI();
  if (me) return d.run({ do: 'route', places: [say.me, to.name], topic: null }, [point(say.me, me), to]);
  const from = (p: Place) => void show(d.text, { do: 'route', places: [p.name, to.name], topic: null, known: [p, to] } as Parameters<typeof show>[1], { text: d.text, own: true });
  d.answer({
    title: say.from(saved.name),
    text: say.fromText,
    own: true,
    rows: [
      {
        name: say.centre,
        value: '',
        run() {
          const c = mapState.get().map?.camera().center;
          if (c) from(point(say.centre, [c[0], c[1]]));
        },
      },
      ...(places.get().items ?? []).filter((p) => p.id !== saved.id).slice(0, 6).map((p) => ({ name: p.name, value: '', run: () => from(point(p.name, p.position)) })),
    ],
    actions: [{ label: say.here, icon: LocateFixed, run: () => void locate().then((p) => p && from(point(say.me, p))) }],
  });
}

async function offline(name: string | undefined, d: Doing) {
  const work = import('./self-offline');
  if (name) {
    // The view takes the area around the middle of the map.
    const p = await placeOf(spot(name)[0]?.name ?? name, d);
    if (d.signal.aborted) return;
    d.map.flyTo({ center: p.at, zoom: 11 });
  }
  (await work).answerOffline(d);
}

// ---------------------------------------------------------------- switches --

/** The catalogue comes a moment after Nano is opened. */
async function catalogOf(signal: AbortSignal): Promise<readonly CatalogLayer[] | null> {
  for (let i = 0; i < 20 && !signal.aborted; i++) {
    const c = catalogStore.get().catalog;
    if (c) return c.layers;
    await new Promise((r) => setTimeout(r, 200));
  }
  return null;
}
interface Told {
  name: string;
  /** What came of it, in a whole phrase. */
  said: string;
  text?: string;
  layer?: CatalogLayer;
  /** Several layers fit equally well. */
  list?: readonly Found[];
}
const timeOf = (l: CatalogLayer) => l.time?.observed ?? l.time?.issued ?? l.time?.fetched ?? undefined;
const creditOf = (list: readonly (CatalogLayer | undefined)[]) => {
  const sources = list.flatMap((l) => (l?.source ? [{ name: l.source.attribution, at: timeOf(l) }] : []));
  return sources.length ? { note: [...new Set(sources.map((s) => s.name))].join('; '), how: { sources } } : {};
};
const layersButton = (lang: Language) => ({ label: selfDict[lang].layers, icon: Layers, run: () => go({ panel: 'layers' }) });
const nothingIn = (l: CatalogLayer, name: string, lang: Language) => (l.count === 0 ? nameOf(l.nothing, lang, selfDict[lang].empty(name)) : '');

async function switchAll(list: readonly Switch[], d: Doing) {
  const told: Told[] = [];
  for (const s of list) {
    const x = await switchOne(s, d);
    if (d.signal.aborted) return;
    told.push(x);
  }
  // The request itself may have changed the language.
  const { language: lang } = settings.get();
  const say = selfDict[lang];
  const one = told.length === 1 ? told[0]! : null;
  if (one?.list) {
    const { on } = list[0]!;
    return d.answer({ title: one.said, text: '', rows: one.list.map((f) => ({ name: f.name, value: f.kind ? nameOf(f.layer.names, lang, f.layer.id) : '', run: () => pick(f, on) })) });
  }
  d.answer({
    title: one ? one.said : say.done,
    text: one?.text ?? '',
    ...(!one && { rows: told.map((x) => ({ name: x.said, value: '' })) }),
    ...creditOf(told.map((x) => x.layer)),
    actions: [layersButton(lang)],
  });
}
/** What was pressed in the list of layers: a request of its own, so that it can be undone. */
let pressed: { f: Found; on: boolean } | null = null;
function pick(f: Found, on: boolean) {
  pressed = { f, on };
  void show(`${on ? '+' : '−'} ${f.name}`);
}
export async function switchPicked(d: Doing) {
  const p = pressed;
  // "Again": the same once more is what it is already.
  if (!p) return d.fail();
  d.answer({ title: put(p.f, p.on, d), text: nothingIn(p.f.layer, p.f.name, d.lang), ...creditOf([p.f.layer]), actions: [layersButton(d.lang)] });
}

async function switchOne({ on, what }: Switch, d: Doing): Promise<Told> {
  const say = selfDict[d.lang];
  const look = lookOf(what);
  if (look && 'language' in look) {
    settings.set({ language: look.language });
    return { name: what, said: selfDict[look.language].tongue };
  }
  if (look) {
    chooseStyle(look.style);
    return { name: what, said: say.look((look.style === 'system' ? say.asDevice : viewDict[d.lang].styles[look.style]).toLowerCase()) };
  }
  if (EVERYTHING.test(what)) {
    if (on) return { name: what, said: say.full(MAX_LAYERS) };
    d.lasting(() => ({ layers: {}, sky: { satellites: false, aircraft: false, ships: false } }));
    nav.set({ hexes: null });
    return { name: what, said: say.allOff };
  }
  const state = (name: string, was: boolean): Told => ({ name, said: was === on ? say.already(name, on) : on ? say.on(name) : say.off(name) });
  if (EVENTS.test(what)) {
    const was = nav.get().events;
    if (was !== on) go({ events: on, panel: null });
    return state(say.events, was);
  }
  const flying = flyingIn(what);
  if (flying) {
    const { sky, flyer } = nav.get();
    if (!on && flyer && SKY_OF[flyer.kind] === flying) nav.set({ flyer: null, panel: null });
    d.lasting((now) => ({ ...now, sky: { ...now.sky, [flying]: on } }));
    return state(say.sky[flying], sky[flying]);
  }
  const all = await catalogOf(d.signal);
  if (!all) return { name: what, said: say.catalogAway };
  const found = layersNamed(what, all, d.lang, (t) => layersOf(t, all));
  // To switch off, only what is on can be meant.
  const { layers } = nav.get();
  const fit = on ? found : found.filter((f) => isOn(f.layer, layers));
  if (!found.length) return { name: what, said: say.noLayer(what), text: say.noLayerText };
  if (!fit.length) return state(found[0]!.name, false);
  const several = equals(fit);
  if (several.length > 1) return { name: what, said: say.whichLayer(what), list: several };
  const [{ name, layer }] = fit as [Found];
  return { name, said: put(fit[0]!, on, d), text: nothingIn(layer, name, d.lang), layer };
}
/** Switches it and says what came of it. */
function put({ layer, kind, name }: Found, on: boolean, d: Doing): string {
  const say = selfDict[d.lang];
  if (layer.closed) return say.closed(name, nameOf(layer.closed.reason, d.lang, ''));
  const { layers } = nav.get();
  const now = isOn(layer, layers);
  const chosen = layers[layer.id];
  const has = now && (typeof chosen !== 'object' || (kind !== null && chosen.includes(kind)));
  if (on ? has : !now) return say.already(name, on);
  if (on && !now && !isBase(layer) && countOn(catalogStore.get().catalog?.layers ?? [], layers) >= MAX_LAYERS) return say.full(MAX_LAYERS);
  const ids = layer.categories.map((c) => c.id);
  const set = new Set(now ? (typeof chosen === 'object' ? chosen : ids) : []);
  if (kind) set[on ? 'add' : 'delete'](kind);
  const choice = !kind ? on : set.size === ids.length ? true : set.size ? [...set] : false;
  d.lasting((x) => ({ ...x, layers: withChoice(x.layers, layer, choice) }));
  return on ? say.on(name) : say.off(name);
}

// --------------------------------------------------------------------- why --

const FACT_SOURCE: Record<string, 'weather' | 'people'> = { temperature: 'weather', wind: 'weather', people: 'people' };
/** What lies on the map now, and what the numbers of the show are of. */
function howOfShow(lang: Language): How {
  const own = prior.state.stops.find((s) => s.how)?.how;
  if (own) return own;
  const layers = catalogStore.get().catalog?.layers ?? [];
  const sources: { name: string; at?: string | number }[] = [];
  const add = (l: CatalogLayer | undefined) => l?.source && !sources.some((s) => s.name === l.source!.attribution) && sources.push({ name: l.source.attribution, at: timeOf(l) });
  for (const l of layers) if (!isBase(l) && isOn(l, nav.get().layers)) add(l);
  const { stops } = prior.state;
  const kinds = new Set(stops.flatMap((s) => s.facts.map((f) => FACT_SOURCE[f.id])));
  if (kinds.has('weather')) add([...modelsOf(layers).values()][0]?.[0]);
  if (kinds.has('people')) add(layers.find((l) => l.id.startsWith('kontur-population') && l.count));
  for (const a of datasets.get().current?.attribution ?? []) if (!sources.some((s) => s.name === a.text)) sources.push({ name: a.text });
  const notes = [...new Set(stops.map((s) => s.note).filter((n): n is string => !!n))];
  return { sources: [...notes.map((name) => ({ name })), ...sources], method: selfDict[lang].byShow };
}
function whyOf(lang: Language): Answer {
  const say = selfDict[lang];
  const back = prior.state;
  const { answer, stops } = back;
  if (!answer && !stops.length) return { title: say.noWhy, text: say.noWhyText };
  const how: How = answer ? (answer.how ?? { sources: answer.note ? [{ name: answer.note }] : [] }) : howOfShow(lang);
  const when = (at: string | number | undefined) => (at === undefined ? '' : say.asOf(typeof at === 'number' ? exact(at, lang) : at));
  return {
    title: say.whyTitle,
    text: [answer?.model && say.byModel, how.method ?? (answer && !answer.how && (answer.note ? say.onlySource : say.noSource)), how.limits && `${say.limits}: ${how.limits}`].filter(Boolean).join(' '),
    rows: [...(how.steps ?? []).map((s) => ({ name: s.name, value: s.value })), ...how.sources.map((s) => ({ name: s.name, value: when(s.at) }))],
    own: answer?.own,
    actions: [{ label: say.backTo, icon: ArrowLeft, run: () => nano.set({ ...back, open: true, phase: 'done', problem: null, steps: null }) }],
  };
}

// -------------------------------------------------------------------- undo --

async function undo(d: Doing) {
  let what: string | null;
  try {
    what = await undoLast();
  } catch {
    return d.answer({ title: selfDict[d.lang].undoFailed, text: '' });
  }
  // The language may be the one that has come back.
  const say = selfDict[settings.get().language];
  if (what === null) return d.answer({ title: say.nothing, text: say.nothingText });
  // What was told before stands there again; otherwise it is said what has gone.
  if (nano.get().answer || nano.get().stops.length) return void toast(say.undone(what));
  d.answer({ title: say.undone(what), text: '' });
}
