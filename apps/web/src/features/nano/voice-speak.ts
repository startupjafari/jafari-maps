import type { Language } from '@jafari/maps';
import { nanoDict } from '../../i18n/nano';
import { api } from '../../lib/api';
import { settings } from '../../lib/settings';
import { load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { factText } from './facts';
import { nano, type Stop } from './store';
import type { Answer } from './turns';
import { aloud, sentences } from './voice-words';

/** What the server hears and speaks, and whether answers are read aloud. */
interface Voice {
  listen: readonly string[];
  speak: readonly string[];
  /** Languages it often mishears: a person looks at the words before the map flies. */
  unsure: readonly string[];
  on: boolean;
}
export const voice = createStore<Voice>({ listen: [], speak: [], unsure: [], on: load('nano-aloud', (v) => typeof v === 'boolean', false) });
export const useVoice = <R>(select: (s: Voice) => R) => useStore(voice, select);

/** A voice of the device itself. One that asks a cloud is never taken. */
const ownVoice = (lang: Language) => globalThis.speechSynthesis?.getVoices().find((v) => v.localService === true && v.lang.toLowerCase().startsWith(lang)) ?? null;
export const canSpeak = (lang: Language) => voice.get().speak.includes(lang) || !!ownVoice(lang);

let context: AudioContext | null = null;
/** Browsers let a page sound only after a press; to be called in one. */
export function wake() {
  context ??= new AudioContext();
  if (context.state === 'suspended' && !nano.get().paused) void context.resume().catch(() => {});
  return context;
}

let speech: AbortController | null = null;
/** Silence now, without a click at the end. */
export function hush() {
  speech?.abort();
  speech = null;
}
/** Until the next request: whoever has stopped the show does not want to hear it either. */
export function hushShow() {
  quiet = true;
  hush();
}

/** A show waits for the end of a phrase. */
export const isSpeaking = () => !!speech;

/** What Escape does before it touches the camera; `false`: nothing was sounding. */
export function stopSpeaking(): boolean {
  const was = !!speech;
  if (was) hushShow();
  return was;
}

async function fetchSound(text: string, lang: Language, signal: AbortSignal): Promise<AudioBuffer> {
  const r = await fetch('/api/v1/voice/speak', { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ text, lang }), signal });
  if (!r.ok) throw new Error(`voice ${r.status}`);
  return wake().decodeAudioData(await r.arrayBuffer());
}

function play(sound: AudioBuffer, signal: AbortSignal): Promise<void> {
  const c = wake();
  const source = new AudioBufferSourceNode(c, { buffer: sound });
  const gain = new GainNode(c);
  source.connect(gain).connect(c.destination);
  return new Promise((resolve) => {
    source.onended = () => resolve();
    const stop = () => {
      gain.gain.setTargetAtTime(0, c.currentTime, 0.04);
      source.stop(c.currentTime + 0.2);
      resolve();
    };
    if (signal.aborted) return resolve();
    signal.addEventListener('abort', stop, { once: true });
    source.start();
  });
}

function playOwn(text: string, own: SpeechSynthesisVoice, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const u = new SpeechSynthesisUtterance(text);
    u.voice = own;
    u.lang = own.lang;
    u.onend = u.onerror = () => resolve();
    signal.addEventListener('abort', () => (speechSynthesis.cancel(), resolve()), { once: true });
    speechSynthesis.speak(u);
  });
}

/** In parts that are quick to make: the first sounds while the next is being made. */
export function partsOf(text: string, most = 240): string[] {
  const out: string[] = [];
  for (const s of text.match(/[^.!?…]+[.!?…]*\s*/g) ?? []) {
    const last = out.at(-1);
    if (last !== undefined && (last + s).length <= most) out[out.length - 1] = last + s;
    else for (let i = 0; i < s.length; i += 580) out.push(s.slice(i, i + 580));
  }
  return out.map((s) => s.trim()).filter((s) => /[\p{L}\p{N}]/u.test(s));
}

/** Says it now, whatever was being said. */
export async function say(text: string, lang: Language) {
  hush();
  const mine = new AbortController();
  speech = mine;
  const { signal } = mine;
  try {
    if (!voice.get().speak.includes(lang)) {
      const own = ownVoice(lang);
      if (own) await playOwn(text, own, signal);
      return;
    }
    let next: Promise<AudioBuffer> | null = null;
    const parts = partsOf(text);
    for (const [i, part] of parts.entries()) {
      const sound = await (next ?? fetchSound(part, lang, signal));
      next = i + 1 < parts.length ? fetchSound(parts[i + 1]!, lang, signal) : null;
      // It is waited for after this part has sounded.
      next?.catch(() => {});
      await play(sound, signal);
      if (signal.aborted) return;
    }
  } catch {
    // Everything that is said is also written: silence is no loss.
  } finally {
    if (speech === mine) speech = null;
  }
}

/** The request that was spoken: its answer sounds even when the switch is off. */
let asked: string | null = null;
export const askedAloud = (text: string) => {
  asked = text;
};
let voiced = false;
/** What is being carried out was asked to be told aloud, whatever the switch says. Only this request. */
export function speakNow() {
  voiced = true;
  wake();
}
/** What was spoken and not found, so that it can be corrected by hand. */
export const misheard = () => (voiced && nano.get().problem ? nano.get().text : '');

let quiet = false;
/** Of the show before: "closer" moves the camera and leaves these words, which were heard already. */
let heard: Words | null = null;
let present: Words | null = null;
interface Words {
  stops: readonly Stop[];
  answer: Answer | null;
}
let said = '';
let waited = '';
let timer = 0;
/** Numbers of a stop come from the server and may be late; the name does not wait for them longer. */
const FACTS = 900;

function follow() {
  const s = nano.get();
  const lang = settings.get().language;
  if (!s.open) {
    hush();
    ends?.forEach((f) => f());
    ends = null;
    voiced = false;
    return;
  }
  if (s.phase === 'thinking') {
    hush();
    if (said !== `> ${s.text}`) {
      voiced = asked === s.text;
      asked = null;
      quiet = false;
      heard = present;
    }
    said = `> ${s.text}`;
    waited = '';
    return;
  }
  if (context && s.paused) void context.suspend();
  else if (context?.state === 'suspended') void context.resume().catch(() => {});
  present = { stops: s.stops, answer: s.answer };
  const again = !!heard && (s.stops.length > 0 || !!s.answer) && s.stops === heard.stops && s.answer === heard.answer;
  if ((again && !s.problem) || quiet || s.phase === 'looking' || !(voice.get().on || voiced) || !canSpeak(lang)) return;

  const tell = (key: string, text: string) => {
    if (said === key) return;
    said = key;
    void say(aloud(text, lang), lang);
  };
  const d = nanoDict[lang];
  if (s.problem) return tell('problem', typeof s.problem === 'string' ? d[s.problem] : 'say' in s.problem ? s.problem.say : d.notFound(s.problem.missing));
  if (s.answer) return tell(`answer ${s.answer.title}`, sentences(s.answer.title, s.answer.text));
  const stop = s.stops[s.index];
  if (!stop) return;
  const key = `${s.index} ${stop.key}`;
  if (!s.there) {
    // The camera goes on: what was said of the last stop does not run into this one.
    if (said !== key) hush();
    return;
  }
  if (said === key) return;
  if (stop.say) return tell(key, sentences(stop.title, stop.say));
  const fact = stop.facts[0];
  if (!fact && waited !== key) {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      waited = key;
      follow();
    }, FACTS);
    return;
  }
  tell(key, sentences(stop.title, fact && `${fact.label}: ${factText(fact, lang)}`));
}

let ends: (() => void)[] | null = null;
/** Listens to the show until Nano is closed. */
export function followShow() {
  if (ends) return;
  ends = [nano.subscribe(follow), voice.subscribe(follow)];
  api<{ listen: string[]; speak: string[]; unsure?: string[] }>('/voice').then(
    ({ listen, speak, unsure = ['kk'] }) => voice.set({ listen, speak, unsure }),
    () => voice.set({ listen: [], speak: [] }),
  );
  // Voices of the device come later than the page.
  globalThis.speechSynthesis?.addEventListener('voiceschanged', refresh);
}
const refresh = () => voice.set({ speak: [...voice.get().speak] });

export function setAloud(on: boolean) {
  save('nano-aloud', on);
  if (on) wake();
  else hush();
  voice.set({ on });
}
