import type { Language } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { keepDict } from '../../i18n/nano-story';
import { EMPTY, nav, serialize } from '../../lib/nav';
import { settings } from '../../lib/settings';
import { share } from '../../lib/share';
import { isObject, load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import type { Light } from './light';
import type { Action, Plan, Topic } from './plan';

/** A request as it can be said again on another day: names and no places, which are found anew. */
export interface Ask {
  text: string;
  /** What it meant, when the words alone say too little: "and in Rome?". */
  plan?: Plan & { light?: Light };
  /** About a file or places of the user: never in a link. */
  own?: boolean;
  /** On whose map it was said; without it, that of the Earth. */
  body?: string;
}
export interface Saved extends Ask {
  name: string;
}

export const LONGEST = 300;
const MOST = 30;
const ACTIONS: readonly Action[] = ['fly', 'show', 'tour', 'compare', 'route', 'report'];
const LIGHTS: readonly Light[] = ['night', 'day', 'sunset', 'sunrise'];

/** Text of others: no controls, nothing that turns the direction of writing, one line of the length the field takes. */
export const cleanText = (v: unknown): string =>
  typeof v === 'string'
    ? v.slice(0, 4 * LONGEST).normalize('NFC').replace(/[\p{C}\p{Zl}\p{Zp}]/gu, ' ').replace(/\s+/g, ' ').trim().slice(0, LONGEST).trim()
    : '';

const isPlan = (v: unknown) =>
  isObject(v) && ACTIONS.some((a) => a === v.do) && Array.isArray(v.places) && v.places.length <= 6 && v.places.every((p) => typeof p === 'string' && p.length <= LONGEST) && (v.topic === null || typeof v.topic === 'string') && (v.light === undefined || LIGHTS.some((l) => l === v.light));
const isSaved = (v: unknown): v is Saved => isObject(v) && typeof v.text === 'string' && !!v.text && typeof v.name === 'string' && (v.plan === undefined || isPlan(v.plan));
/** One broken entry does not take the others with it. */
const isList = (v: unknown): v is unknown[] => Array.isArray(v);

export const saved = createStore<{ list: readonly Saved[] }>({ list: load('nano-saved', isList, []).filter(isSaved).slice(0, MOST) });
export const useSaved = () => useStore(saved, (s) => s.list);
/** Those of the world on the screen. */
export const ofWorld = (list: readonly Saved[], world: string | null) => list.filter((x) => (x.body ?? null) === world);

const same = (a: Ask, b: Ask) => a.text === b.text && a.body === b.body && JSON.stringify(a.plan) === JSON.stringify(b.plan);
export const isKept = (list: readonly Saved[], ask: Ask) => list.some((x) => same(x, ask));
const put = (list: readonly Saved[]) => {
  if (!save('nano-saved', list)) return false;
  saved.set({ list });
  return true;
};

/** A follow-up is called by what it was about. */
export const nameOf = (ask: Ask) => ask.plan?.places.join(', ') || ask.text;

export function toggleKept(ask: Ask) {
  const d = keepDict[settings.get().language];
  const { list } = saved.get();
  if (isKept(list, ask)) return void (put(list.filter((x) => !same(x, ask))) && toast(d.dropped));
  if (list.length >= MOST) return toast(d.full, { tone: 'error' });
  if (put([{ ...ask, name: nameOf(ask) }, ...list])) toast(d.kept);
  else toast(d.notKept, { tone: 'error' });
}
export const rename = (x: Saved, name: string) => put(saved.get().list.map((y) => (y === x ? { ...y, name: cleanText(name) || nameOf(y) } : y)));
export const removeSaved = (x: Saved) => put(saved.get().list.filter((y) => y !== x));

/** The words alone say it all, and they are not about anything of the user. */
export const canShare = (ask: Ask) => !ask.own && !ask.plan;
/** The map as it was before Nano is not a part of the request: only the camera, for the time until it is shown. */
export function linkOf(ask: Ask): string {
  const { camera, dataset, body } = nav.get();
  const hash = serialize({ ...EMPTY, body, camera, dataset });
  return `${location.origin}${location.pathname}${hash || '#'}${hash ? '&' : ''}ask=${encodeURIComponent(ask.text)}`;
}
export const shareAsk = (ask: Ask, lang: Language) => share(ask.text, linkOf(ask), keepDict[lang].copied);

/** Only what can be said again: places of the last show are not kept. */
export const portable = (p: { do: Action; places: readonly string[]; topic: Topic | null; light?: Light }): Ask['plan'] => ({ do: p.do, places: [...p.places], topic: p.topic, ...(p.light && { light: p.light }) });
