import type { Language } from '@jafari/maps';
import { t } from '../../i18n';
import { roadDict } from '../../i18n/nano-road';
import { makeFormat } from '../../i18n/quantities';
import { api, type Profile } from '../../lib/api';
import { settings } from '../../lib/settings';
import { load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { canSpeak, hush, say, voice, wake } from '../nano/voice-speak';
import { aloud } from '../nano/voice-words';
import { trip } from './follow';

/* The words of a trip aloud: twice before every manoeuvre, when the way is lost, and at the end. */

const store = createStore<{ on: boolean }>({ on: load('guide-voice', (v) => typeof v === 'boolean', false) });
export const useGuided = () => useStore(store, (s) => s.on);
export const guided = () => store.get().on;
export function setGuided(on: boolean) {
  save('guide-voice', on);
  store.set({ on });
  if (on) wake();
  else hush();
}

/** Metres before a manoeuvre: to get ready, and to do it. */
const WHEN: Record<Profile, readonly [number, number]> = { car: [450, 90], truck: [600, 120], bicycle: [150, 35], foot: [60, 15] };

interface Seen {
  /** Which manoeuvre is ahead, counted from the start. */
  step: number;
  metres: number;
}
/** What is to be said now: `ready` or `now`; `null`: nothing, or it has been said. */
export function cue(profile: Profile, { step, metres }: Seen, said: ReadonlySet<string>): 'ready' | 'now' | null {
  const [ready, now] = WHEN[profile];
  if (metres <= now) return said.has(`${step} now`) ? null : 'now';
  // Not when the second word would come right after it.
  return metres <= ready && metres > now * 1.6 && !said.has(`${step} ready`) && !said.has(`${step} now`) ? 'ready' : null;
}
/** As one would say it: "in 300 metres" and not "in 287". */
export const rounded = (m: number) => (m >= 100 ? Math.round(m / 50) * 50 : Math.max(10, Math.round(m / 10) * 10));

/** What the server can say; Jafari Nano asks it too, but may never have been opened. */
async function voices() {
  if (voice.get().speak.length) return;
  const { listen, speak, unsure = ['kk'] } = await api<{ listen: string[]; speak: string[]; unsure?: string[] }>('/voice').catch(() => ({ listen: [], speak: [] as string[], unsure: undefined }));
  voice.set({ listen, speak, unsure });
}

let said = new Set<string>();
let route: unknown = null;
let lost = false;
let done = false;
function follow() {
  const { now } = trip.get();
  if (!now) {
    if (route) hush();
    [route, lost, done, said] = [null, false, false, new Set()];
    return;
  }
  const lang: Language = settings.get().language;
  const talks = store.get().on && canSpeak(lang);
  const w = roadDict[lang].spoken;
  const f = makeFormat(lang, t().units);
  const tell = (text: string) => talks && void say(aloud(text, lang), lang);
  if (route !== now.route) {
    const first = route === null;
    [route, said] = [now.route, new Set()];
    if (first) {
      const { distance, duration } = now.route;
      void voices().then(() => {
        if (trip.get().now && store.get().on && canSpeak(lang)) void say(aloud(w.start(f.distance(distance), f.duration(duration)), lang), lang);
      });
    } else if (lost) tell(w.again);
    lost = false;
  }
  if (now.arrived) {
    if (!done) tell(w.arrived);
    done = true;
    return;
  }
  const p = now.progress;
  if (!p || now.signal !== 'ok') return;
  if (p.status === 'off_route') {
    if (!lost) tell(w.off);
    lost = true;
    return;
  }
  if (p.status !== 'on_route') return;
  lost = false;
  const step = now.route.legs.slice(0, p.leg).reduce((s, l) => s + l.steps.length, 0) + p.step + 1;
  const next = now.route.legs.flatMap((l) => l.steps)[step];
  // "Keep on" needs no words, and a new leg begins where the last one ended.
  if (!next || next.maneuver === 'depart' || next.maneuver === 'continue') return;
  const what = cue(now.ask.profile, { step, metres: p.stepLeft }, said);
  if (!what) return;
  said.add(`${step} ${what}`);
  tell(what === 'now' ? w.now(next.instruction) : w.in(f.distance(rounded(p.stepLeft)), next.instruction));
}

let begun = false;
/** Listens to the trip as long as the page lives; silent until it is turned on. */
export function followTrip() {
  if (begun) return;
  begun = true;
  trip.subscribe(follow);
  follow();
}
