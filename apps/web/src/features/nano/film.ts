import type { JafariMap, Language, LngLat, Shot } from '@jafari/maps';
import { filmDict } from '../../i18n/nano-film';
import { datasets } from '../../lib/data';
import { nav } from '../../lib/nav';
import { settings, resolved, STYLE_FACTS } from '../../lib/settings';
import { mapState } from '../../map/controller';
import { otherCredits } from '../DatasetFacts';
import { dayPicture, nightPicture } from '../atmosphere/store';
import { catalogStore, isOn } from '../layers/store';
import { groundPictures } from '../view/ground';
import { factText } from './facts';
import { film, type Format } from './film-store';
import { Mp4 } from './mp4';
import { makeRoom, taken } from './room';
import { aheadOf, dressScene, reel, setScreen, waitOnPlanet } from './show';
import { voice } from './voice-speak';
import { aloud, sentences } from './voice-words';
import type { Reel, ReelScene } from './turns';
import { WebM } from './webm';

const FPS = 30;
const RATE = 48_000;
/** Longer films take the memory of a phone, ms. */
export const MOST = 120_000;
/** The name of the film stands over the first scene, and the sources over the end, ms. */
const TITLE = 2600;
const END = 3200;
/** Of a phrase after the last word, ms. */
const BREATH = 700;
/** So long a frame waits for its tiles; what comes later appears in the next ones, ms. */
const PATIENCE = 1500;
const BLUE = '#6ca8ff';
/** The sign of Jafari Maps, 24 × 24. */
const SIGN = 'M10 5.5H15V11.96L11 16.6 6.94 11.87 4.26 14.13 11 22 18.5 13.24V2H10ZM5.2 2h2.1a.7.7 0 0 1 .7.7v2.1a.7.7 0 0 1-.7.7H5.2a.7.7 0 0 1-.7-.7V2.7a.7.7 0 0 1 .7-.7Z';

const LAY = {
  wide: { width: 1280, height: 720, ratio: 1.5, card: 400 },
  tall: { width: 540, height: 960, ratio: 2, card: 500 },
} as const;

const over = (signal: AbortSignal) => {
  if (signal.aborted) throw new DOMException('The recording was cancelled', 'AbortError');
};

// ------------------------------------------------------------------- time --
export interface Timed {
  scene: ReelScene;
  /** Factor of the movements. */
  pace: number;
  /** The voice of the scene, ms. */
  voice: number;
}
const lengthOf = (shots: readonly Shot[]) => shots.reduce((n, s) => n + (s.ms ?? 2500), 0);
/** From the last but one shot on the camera is at the place. */
const arrival = (shots: readonly Shot[], route: boolean) => (route ? 0 : Math.max(0, shots.length - 2));
/** The shots of a scene so long that the phrase is said over them. */
export function paced(shots: readonly Shot[], { scene, pace, voice }: Timed): { shots: Shot[]; turns: number; at: number } {
  const quick = shots.map((s) => ({ ...s, ms: Math.round((s.ms ?? 2500) * pace) }));
  const first = arrival(quick, scene.stop.key === 'route');
  const at = lengthOf(quick.slice(0, first));
  let turns = Math.round((scene.turns ?? 0) * pace);
  const lack = voice ? voice + BREATH - (lengthOf(quick) - at) - turns : 0;
  if (lack > 0) {
    if (turns) turns += lack;
    else quick.at(-1)!.ms += lack;
  }
  return { shots: quick, turns, at };
}
/** A long show goes faster, and if that is not enough, without some of its middle: how it began and ended is seen in any case. */
export function plan(scenes: readonly ReelScene[], voices: readonly number[], from: { center: LngLat; zoom: number }, most = MOST - END): Timed[] {
  const total = (list: readonly Timed[]) => {
    let c = from;
    return list.reduce((n, t) => {
      const shots = t.scene.shots(c);
      const last = shots.at(-1);
      c = { center: last?.center ?? c.center, zoom: last?.zoom ?? c.zoom };
      const p = paced(shots, t);
      return n + lengthOf(p.shots) + p.turns;
    }, 0);
  };
  const all = (pace: number) => scenes.map((scene, i): Timed => ({ scene, pace, voice: voices[i] ?? 0 }));
  for (const pace of [1, 0.9, 0.8, 0.7]) if (total(all(pace)) <= most) return all(pace);
  const left = all(0.7);
  while (left.length > 1 && total(left) > most) left.splice(Math.max(1, left.length - 2), 1);
  return left;
}

// ------------------------------------------------------------------ voice --
async function spoken(text: string, lang: Language, signal: AbortSignal): Promise<Float32Array | null> {
  if (!text) return null;
  const parts: Float32Array[] = [];
  // The server takes 600 letters at once.
  for (const part of text.match(/(?:[^.!?…]+[.!?…]*\s*){1,3}/g) ?? [text]) {
    if (!/[\p{L}\p{N}]/u.test(part)) continue;
    const body = JSON.stringify({ text: part.trim().slice(0, 590), lang });
    let r: Response;
    // One voice is made at a time on the server; "later" is not "no".
    for (let i = 0; ; i++) {
      r = await fetch('/api/v1/voice/speak', { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body, signal });
      if (r.ok) break;
      if (r.status !== 503 || i === 12) throw new Error(`voice ${r.status}`);
      await new Promise((f) => setTimeout(f, Math.min(5, Number(r.headers.get('retry-after')) || 1) * 1000));
      over(signal);
    }
    parts.push((await new OfflineAudioContext(1, 1, RATE).decodeAudioData(await r.arrayBuffer())).getChannelData(0));
  }
  const all = new Float32Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  return all;
}

// ---------------------------------------------------------------- writing --
interface Sink {
  width: number;
  height: number;
  /** By the clock of the film or by that of the wall. */
  live: boolean;
  sound: boolean;
  picture(canvas: HTMLCanvasElement, ms: number): Promise<void>;
  hear(samples: Float32Array<ArrayBuffer>, at: number): void;
  finish(ms: number): Promise<Blob>;
  close(): void;
}
const even = (n: number) => 2 * Math.round(n / 2);
const bytes = (v: AllowSharedBufferSource) => (ArrayBuffer.isView(v) ? new Uint8Array(v.buffer.slice(v.byteOffset, v.byteOffset + v.byteLength) as ArrayBuffer) : new Uint8Array(v.slice(0) as ArrayBuffer));

/** What this browser can write: H.264 in MP4, else VP9 or VP8 in WebM, picture by picture; `null`: neither. */
async function encoded(sizes: readonly (readonly [number, number])[], voiced: boolean): Promise<Sink | null> {
  if (typeof VideoEncoder === 'undefined' || typeof VideoFrame === 'undefined') return null;
  let found: { config: VideoEncoderConfig; kind: 'mp4' | 'V_VP9' | 'V_VP8' } | null = null;
  for (const [kind, codec] of [['mp4', 'avc1.640028'], ['mp4', 'avc1.4d0028'], ['mp4', 'avc1.42e028'], ['V_VP9', 'vp09.00.40.08'], ['V_VP8', 'vp8']] as const) {
    for (const [width, height] of sizes) {
      const config: VideoEncoderConfig = { codec, width: even(width), height: even(height), bitrate: Math.round(width * height * 2.9), framerate: FPS, ...(kind === 'mp4' && { avc: { format: 'avc' as const } }) };
      if (!found && (await VideoEncoder.isConfigSupported(config).then((r) => r.supported, () => false))) found = { config, kind };
    }
  }
  if (!found) return null;
  const { config, kind } = found;
  const { width, height } = config;
  const mp4 = kind === 'mp4';
  const sounds: AudioEncoderConfig = mp4 ? { codec: 'mp4a.40.2', sampleRate: RATE, numberOfChannels: 1, bitrate: 96_000 } : { codec: 'opus', sampleRate: RATE, numberOfChannels: 1, bitrate: 64_000 };
  const sound = voiced && typeof AudioEncoder !== 'undefined' && (await AudioEncoder.isConfigSupported(sounds).then((r) => !!r.supported, () => false));
  const file = mp4 ? new Mp4({ width, height, sound: sound ? { rate: RATE, channels: 1, bitrate: 96_000 } : null }) : new WebM({ width, height, codec: kind, sound: sound ? { rate: RATE, channels: 1 } : null });
  let failure: unknown = null;
  const error = (e: unknown) => void (failure ??= e);
  const video = new VideoEncoder({
    error,
    output: (chunk, meta) => {
      const d = meta?.decoderConfig;
      if (d?.description) file.describe('video', bytes(d.description), d.colorSpace);
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      file.add('video', data, chunk.timestamp, chunk.type === 'key');
    },
  });
  video.configure(config);
  const audio = sound
    ? new AudioEncoder({
        error,
        output: (chunk, meta) => {
          if (meta?.decoderConfig?.description) file.describe('audio', bytes(meta.decoderConfig.description));
          const data = new Uint8Array(chunk.byteLength);
          chunk.copyTo(data);
          file.add('audio', data, chunk.timestamp, true);
        },
      })
    : null;
  audio?.configure(sounds);
  let n = 0;
  return {
    width,
    height,
    live: false,
    sound,
    async picture(canvas, ms) {
      if (failure) throw failure;
      const frame = new VideoFrame(canvas, { timestamp: Math.round(ms * 1000), duration: Math.round(1e6 / FPS) });
      video.encode(frame, { keyFrame: n++ % (2 * FPS) === 0 });
      // Every frame is some megabytes of the graphics card.
      frame.close();
      while (video.encodeQueueSize > 4 && !failure) await new Promise((r) => setTimeout(r, 2));
    },
    hear(samples, at) {
      if (!audio || audio.state !== 'configured') return;
      const data = new AudioData({ format: 'f32-planar', sampleRate: RATE, numberOfFrames: samples.length, numberOfChannels: 1, timestamp: Math.round((at / RATE) * 1e6), data: samples });
      audio.encode(data);
      data.close();
    },
    async finish(ms) {
      await video.flush();
      await audio?.flush();
      if (failure) throw failure;
      return file.finish(ms);
    },
    close() {
      if (video.state !== 'closed') video.close();
      if (audio && audio.state !== 'closed') audio.close();
    },
  };
}
/** As the pictures come on the screen: where pages without HTTPS have no encoder. */
function recorded(canvas: HTMLCanvasElement): Sink | null {
  if (typeof MediaRecorder === 'undefined' || !canvas.captureStream) return null;
  const mimeType = ['video/mp4;codecs=avc1.640028', 'video/mp4', 'video/webm;codecs=vp9', 'video/webm'].find((m) => MediaRecorder.isTypeSupported(m));
  if (!mimeType) return null;
  const stream = canvas.captureStream(FPS);
  const recorder = new MediaRecorder(stream, { mimeType, videoBitsPerSecond: 8_000_000 });
  const parts: Blob[] = [];
  recorder.ondataavailable = (e) => void parts.push(e.data);
  return {
    width: canvas.width,
    height: canvas.height,
    live: true,
    sound: false,
    async picture() {
      if (recorder.state === 'inactive') recorder.start(1000);
      await new Promise((r) => requestAnimationFrame(r));
    },
    hear() {},
    finish: () =>
      new Promise((resolve) => {
        recorder.onstop = () => resolve(new Blob(parts, { type: mimeType.split(';')[0]! }));
        recorder.stop();
      }),
    close() {
      if (recorder.state !== 'inactive') recorder.stop();
      for (const t of stream.getTracks()) t.stop();
    },
  };
}

// ---------------------------------------------------------------- drawing --
type Pen = CanvasRenderingContext2D;
/** Words in lines of a width; what does not fit ends with an ellipsis. */
export function wrap(measure: (s: string) => number, text: string, width: number, most: number): string[] {
  const lines: string[] = [];
  for (const word of text.split(/ +/)) {
    const last = lines.at(-1);
    if (last !== undefined && measure(`${last} ${word}`) <= width) lines[lines.length - 1] = `${last} ${word}`;
    else lines.push(word);
  }
  if (lines.length <= most) return lines;
  const cut = lines.slice(0, most);
  let end = cut[most - 1]!;
  while (end.includes(' ') && measure(`${end}…`) > width) end = end.slice(0, end.lastIndexOf(' '));
  cut[most - 1] = `${end.replace(/[,.;:]$/, '')}…`;
  return cut;
}

class Drawer {
  private readonly font = getComputedStyle(document.body).fontFamily;
  constructor(private readonly pen: Pen, private readonly o: { width: number; height: number; card: number; tall: boolean; lang: Language }) {}

  private set(size: number, weight: number, color: string, align: CanvasTextAlign = 'left') {
    this.pen.font = `${weight} ${size}px ${this.font}`;
    this.pen.fillStyle = color;
    this.pen.textAlign = align;
    this.pen.textBaseline = 'alphabetic';
  }
  private lines(text: string, width: number, most: number) {
    return wrap((s) => this.pen.measureText(s).width, text, width, most);
  }

  /** What is said of the scene. In a tall film under the place, in a wide one beside it. */
  card(stop: ReelScene['stop'], alpha: number) {
    if (alpha <= 0) return;
    const { pen, o } = this;
    const [pad, width] = [22, o.card - 44];
    const facts = stop.facts.slice(0, stop.say ? (o.tall ? 3 : 4) : 5);
    this.set(30, 700, '#fff');
    const title = this.lines(stop.title, width, 2);
    this.set(16, 400, '#fff');
    const say = stop.say ? this.lines(stop.say, width, o.tall ? 5 : 7) : [];
    const height = pad + (stop.sub ? 22 : 0) + title.length * 35 + (say.length ? 8 + say.length * 23 : 0) + (facts.length ? 10 + facts.length * 30 : 0) + pad - 6;
    const x = o.tall ? (o.width - o.card) / 2 : 28;
    let y = o.height - 52 - height;
    pen.save();
    pen.globalAlpha = alpha;
    pen.translate(0, (1 - alpha) * 14);
    pen.fillStyle = 'rgba(9,17,31,.78)';
    pen.beginPath();
    pen.roundRect(x, y, o.card, height, 20);
    pen.fill();
    y += pad;
    if (stop.sub) {
      this.set(14, 600, BLUE);
      pen.fillText(this.lines(stop.sub, width, 1)[0]!, x + pad, y + 12);
      y += 22;
    }
    this.set(30, 700, '#fff');
    for (const l of title) pen.fillText(l, x + pad, (y += 35) - 7);
    if (say.length) y += 8;
    this.set(16, 400, 'rgba(255,255,255,.92)');
    for (const l of say) pen.fillText(l, x + pad, (y += 23) - 6);
    if (facts.length) y += 10;
    for (const f of facts) {
      pen.fillStyle = 'rgba(255,255,255,.16)';
      pen.fillRect(x + pad, y, width, 1);
      this.set(18, 700, '#fff', 'right');
      const value = factText(f, o.lang);
      pen.fillText(value, x + pad + width, (y += 30) - 8);
      const room = width - pen.measureText(value).width - 12;
      this.set(14, 500, 'rgba(255,255,255,.72)');
      pen.fillText(this.lines(f.label, room, 1)[0]!, x + pad, y - 9);
    }
    pen.restore();
  }

  /** The light that the page has as an element. */
  beacon([x, y]: readonly [number, number], ms: number, alpha: number) {
    const { pen } = this;
    const k = (ms % 1800) / 1800;
    pen.save();
    pen.globalAlpha = alpha;
    pen.strokeStyle = `rgba(108,168,255,${0.9 * (1 - k)})`;
    pen.lineWidth = 2.5;
    pen.beginPath();
    pen.arc(x, y, 7 + 30 * k, 0, 7);
    pen.stroke();
    pen.fillStyle = '#fff';
    pen.beginPath();
    pen.arc(x, y, 7, 0, 7);
    pen.fill();
    pen.fillStyle = '#2563eb';
    pen.beginPath();
    pen.arc(x, y, 4.5, 0, 7);
    pen.fill();
    pen.restore();
  }

  private sign(x: number, y: number, size: number, color: string) {
    const { pen } = this;
    pen.save();
    pen.translate(x, y);
    pen.scale(size / 24, size / 24);
    pen.fillStyle = color;
    pen.fill(new Path2D(SIGN));
    pen.restore();
  }

  /** On every picture: whose map it is. */
  marks(credits: string) {
    const { pen, o } = this;
    pen.save();
    pen.shadowColor = 'rgba(0,0,0,.75)';
    pen.shadowBlur = 5;
    this.set(17, 700, '#fff', 'right');
    pen.fillText('Jafari Maps', o.width - 22, 38);
    this.sign(o.width - 22 - pen.measureText('Jafari Maps').width - 30, 19, 25, '#fff');
    pen.restore();
    this.set(11.5, 500, '#fff');
    const lines = this.lines(credits, o.width - 28, o.tall ? 2 : 1);
    const height = lines.length * 15 + 9;
    pen.fillStyle = 'rgba(9,17,31,.62)';
    pen.fillRect(0, o.height - height, o.width, height);
    this.set(11.5, 500, 'rgba(255,255,255,.92)');
    lines.forEach((l, i) => pen.fillText(l, 14, o.height - height + 16 + i * 15));
  }

  title(text: string, sub: string, alpha: number) {
    if (alpha <= 0) return;
    const { pen, o } = this;
    pen.save();
    pen.globalAlpha = alpha;
    pen.fillStyle = 'rgba(4,9,18,.42)';
    pen.fillRect(0, 0, o.width, o.height);
    const size = o.tall ? 44 : 58;
    this.set(size, 750, '#fff', 'center');
    const lines = this.lines(text, o.width - 80, 3);
    let y = o.height / 2 - ((lines.length - 1) * size * 1.12) / 2 + size * 0.2;
    for (const l of lines) {
      pen.fillText(l, o.width / 2, y);
      y += size * 1.12;
    }
    if (sub) {
      this.set(19, 500, 'rgba(255,255,255,.85)', 'center');
      pen.fillText(this.lines(sub, o.width - 80, 1)[0]!, o.width / 2, y - size * 0.35);
    }
    pen.restore();
  }

  /** The end: the sources by their full names. */
  end(sources: readonly string[], alpha: number) {
    if (alpha <= 0) return;
    const { pen, o } = this;
    const d = filmDict[o.lang];
    pen.save();
    pen.globalAlpha = alpha;
    pen.fillStyle = 'rgba(4,9,18,.78)';
    pen.fillRect(0, 0, o.width, o.height);
    this.set(15, 500, 'rgba(255,255,255,.85)', 'center');
    const lines = this.lines(`${d.data}: ${sources.join(', ')}`, o.width - (o.tall ? 72 : 320), o.tall ? 14 : 8);
    let y = o.height / 2 - (110 + lines.length * 22) / 2;
    this.sign(o.width / 2 - 28, y, 56, BLUE);
    this.set(26, 700, '#fff', 'center');
    pen.fillText(d.made, o.width / 2, (y += 96));
    this.set(15, 500, 'rgba(255,255,255,.85)', 'center');
    y += 18;
    for (const l of lines) pen.fillText(l, o.width / 2, (y += 22));
    pen.restore();
  }
}

/** The sources of the map itself and of what lies on it now. The first ones must be named on every picture (docs/LICENSING.md). */
function creditsNow(note: string | undefined): { short: string; all: string[] } {
  const d = datasets.get().current;
  const layers = catalogStore.get().catalog?.layers ?? [];
  const choices = nav.get().layers;
  const other = otherCredits(d);
  const list = d?.attribution ?? [];
  const main = [...list.filter((a) => /openstreetmap|overture/i.test(a.text)).map((a) => a.text), ...(d?.terrain ? ['Copernicus DEM © DLR, Airbus'] : [])];
  const pictures = STYLE_FACTS[resolved.get().style].picture ? groundPictures(layers) : [];
  const globe = [pictures.length ? null : dayPicture(layers), nightPicture(layers)];
  const on = [...layers.filter((l) => l.origin === 'source' && isOn(l, choices)), ...pictures, ...globe].flatMap((l) => (l?.source ? [l.source.attribution || l.source.name] : []));
  const more = [...on, ...other.map((a) => a.text), ...(note ? [note.replace(/^[^:]{2,12}:\s*/, '')] : [])];
  const uniq = (v: string[]) => [...new Set(v.filter(Boolean))];
  // The full words that the terms of the heights ask for.
  const full = list.filter((a) => /copernicus/i.test(a.text)).map((a) => a.text);
  return { short: uniq([...main.map((x) => (/openstreetmap/i.test(x) ? '© OpenStreetMap' : x)), ...more]).filter((x, i, v) => !v.some((y, k) => k < i && y.includes(x))).join(' · '), all: uniq([...main.filter((x) => !(full.length && /^Copernicus DEM/.test(x))), ...full, ...more, ...list.filter((a) => /naturalearth/i.test(a.url)).map((a) => a.text)]) };
}

// -------------------------------------------------------------- recording --
const ease = (t: number) => {
  const k = Math.min(1, Math.max(0, t));
  return k * k * (3 - 2 * k);
};
/** What the recording says about itself, for whoever measures it. */
export const measured = { frames: 0, late: 0, ms: 0, took: 0 };

export async function record(format: Format, voiced: boolean, signal: AbortSignal): Promise<{ file: File; ms: number; note: 'mute' | 'noVoice' | 'live' | null }> {
  const { map } = mapState.get();
  const what = reel();
  if (!map || !what) throw new Error('There is nothing to record');
  const lang = settings.get().language;
  const lay = LAY[format];
  const canvas = document.createElement('canvas');
  const weak = ((navigator as { deviceMemory?: number }).deviceMemory ?? 8) < 4;
  const [large, small] = [1, 2 / 3].map((k) => [even(lay.width * lay.ratio * k), even(lay.height * lay.ratio * k)] as const) as [readonly [number, number], readonly [number, number]];
  const voiceless = !voiced || !voice.get().speak.includes(lang);
  let sink = await encoded(weak ? [small] : [large, small], !voiceless);
  if (!sink) {
    [canvas.width, canvas.height] = small;
    sink = recorded(canvas);
  }
  if (!sink) throw new DOMException('This browser cannot write a film', 'NotSupportedError');
  [canvas.width, canvas.height] = [sink.width, sink.height];
  const [home, room] = [map.camera(), { ...taken }];
  what.before?.();
  const waited = waitOnPlanet(map, signal);
  try {
    over(signal);
    // Everything is said before the first picture: how long a scene takes depends on its phrase.
    const began = performance.now();
    let mute = false;
    const voices: (Float32Array | null)[] = what.scenes.map(() => null);
    if (!voiceless && sink.sound) {
      for (const [i, { stop }] of what.scenes.entries()) {
        const text = sentences(stop.title, stop.say ?? (stop.facts[0] && `${stop.facts[0].label}: ${factText(stop.facts[0], lang)}`));
        if (!text || mute) continue;
        voices[i] = await spoken(aloud(text, lang), lang, signal).catch(() => ((mute = true), null));
      }
    }
    over(signal);
    const spoke = sink.sound;
    if (mute) voices.fill(null);
    // A silent track would only look like a fault.
    if (!voices.some(Boolean)) sink.sound = false;
    // The planet has come before us by then: the film begins with it.
    await new Promise((r) => setTimeout(r, Math.max(0, 1700 - (performance.now() - began))));
    over(signal);
    waited();
    const ms = await shoot(map, what, voices, sink, canvas, format, signal);
    film.set({ step: 'finishing', part: 1 });
    const blob = await sink.finish(ms);
    over(signal);
    const name = `Jafari-Maps-${what.title.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '').slice(0, 60) || 'film'}.${blob.type.endsWith('mp4') ? 'mp4' : 'webm'}`;
    return { file: new File([blob], name, { type: blob.type }), ms, note: sink.live ? 'live' : mute ? 'mute' : !voiceless && !spoke ? 'noVoice' : null };
  } finally {
    waited();
    what.after?.();
    sink.close();
    makeRoom(map, room);
    map.jumpTo(home);
    // The memory of the picture goes back at once, not when the garbage is collected.
    canvas.width = canvas.height = 0;
  }
}

/** Plays the show once more by the clock of the film, draws the words over it and hands every picture on. */
async function shoot(map: JafariMap, what: Reel, voices: readonly (Float32Array | null)[], sink: Sink, canvas: HTMLCanvasElement, format: Format, signal: AbortSignal): Promise<number> {
  const lay = LAY[format];
  const tall = format === 'tall';
  const { width, height } = lay;
  const lang = settings.get().language;
  const pen = canvas.getContext('2d', { alpha: false })!;
  const draw = new Drawer(pen, { width, height, card: lay.card, tall, lang });
  const before = map.camera();
  // What is shown stands beside the words, or over them.
  const free = tall ? { left: 0, bottom: 330 } : { left: lay.card + 20, bottom: 20 };
  setScreen({ width, height, ...free });
  const camera = map.record({ width, height, ratio: sink.width / width });
  let n = 0;
  let began = 0;
  let heard = 0;
  let clip: { samples: Float32Array; from: number } | null = null;
  measured.frames = measured.late = 0;
  const started = performance.now();
  let whole = 1;
  /** One picture of the film. `lay`: what is drawn over the map. */
  const shot = async (over_: (ms: number) => void, credits: string) => {
    over(signal);
    const ms = sink.live ? performance.now() - (began ||= performance.now()) : (n * 1000) / FPS;
    const { whole: ready } = await camera.frame(
      ms,
      (c) => {
        pen.setTransform(1, 0, 0, 1, 0, 0);
        pen.drawImage(c, 0, 0, canvas.width, canvas.height);
        pen.setTransform(canvas.width / width, 0, 0, canvas.height / height, 0, 0);
        over_(ms);
        draw.marks(credits);
      },
      sink.live ? 30 : PATIENCE,
    );
    over(signal);
    await sink.picture(canvas, ms);
    n++;
    measured.frames++;
    if (!ready) measured.late++;
    if (sink.sound) {
      const to = Math.round(((ms + 1000 / FPS) * RATE) / 1000);
      const samples = new Float32Array(to - heard);
      if (clip) samples.set(clip.samples.subarray(Math.max(0, heard - clip.from), Math.max(0, to - clip.from)));
      sink.hear(samples, heard);
      heard = to;
    }
    if (n % 10 === 0) film.set({ step: 'making', part: Math.min(0.99, ms / whole) });
    return ms;
  };
  try {
    makeRoom(map, free);
    const scenes = plan(what.scenes, voices.map((v) => (v ? (v.length / RATE) * 1000 : 0)), before);
    // Of the plan, for the bar: the cameras of the scenes follow each other as they will.
    let c: { center: LngLat; zoom: number } = before;
    whole = END;
    for (const s of scenes) {
      const p = paced(s.scene.shots(c), s);
      whole += lengthOf(p.shots) + p.turns;
      c = { center: p.shots.at(-1)?.center ?? c.center, zoom: p.shots.at(-1)?.zoom ?? c.zoom };
    }
    const sources = new Set<string>();
    let ms = 0;
    let credits = '';
    for (const [i, timed] of scenes.entries()) {
      const { scene } = timed;
      if (scene.topic !== undefined) {
        dressScene(scene.topic);
        // The marks of a layer are asked for by the page, not by the map.
        await new Promise((r) => setTimeout(r, i ? 250 : 900));
      }
      const names = creditsNow(scene.stop.note);
      credits = names.short;
      for (const x of names.all) sources.add(x);
      const p = paced(scene.shots(map.camera()), timed);
      const start = ms;
      const until = start + lengthOf(p.shots) + p.turns;
      let there = Infinity;
      const samples = voices[what.scenes.indexOf(scene)];
      const words = (at: number) => {
        const k = ease((at - there) / 450) * ease((until - at) / 300 + (i === scenes.length - 1 ? 1 : 0));
        const { place } = scene.stop;
        if (place && place.class !== 'country' && place.class !== 'region' && k > 0) draw.beacon(map.project(place.at), at, k);
        // First the name of the film, then the words of its first scene.
        draw.card(scene.stop, i ? k : k * ease((at - TITLE + 300) / 450));
        if (!i) draw.title(what.title, what.sub, ease(at / 350) * ease((TITLE - at) / 450));
      };
      const come = () => {
        if (there < Infinity) return;
        there = ms;
        if (samples) clip = { samples, from: Math.round(((ms + 200) * RATE) / 1000) };
      };
      const first = arrival(p.shots, scene.stop.key === 'route');
      const led = map.play(p.shots, { onShot: (k) => k >= first && come() });
      const next = scenes[i + 1]?.scene;
      const last = p.shots.at(-1)!;
      if (next) map.prepare(aheadOf(next.shots({ center: last.center ?? map.camera().center, zoom: last.zoom ?? map.camera().zoom })));
      let ended = false;
      void led.done.then(() => (ended = true));
      while (!ended) {
        scene.tick?.(Math.min(1, (ms - start) / (until - start)));
        ms = await shot(words, credits);
        await Promise.resolve();
      }
      come();
      // Who wants no motion sees the places one after another; the film still leaves time to read.
      const end = Math.max(until, ms + (matchMedia('(prefers-reduced-motion: reduce)').matches ? 4000 : 0));
      let was = ms;
      const spun = ms;
      while (ms < end) {
        if (p.turns && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
          const { center } = map.camera();
          const k = Math.min(1, (ms - spun) / 900, Math.max(0.05, (end - ms) / 900));
          const lon = center[0] + ((scene.speed ?? 14) * Math.max(0, k) * (ms - was)) / 1000;
          map.jumpTo({ center: [lon > 180 ? lon - 360 : lon, center[1]] });
        }
        was = ms;
        scene.tick?.(Math.min(1, (ms - start) / (until - start)));
        const at = ms;
        ms = await shot(words, credits);
        // By the clock of the film a picture may be the first one of this very moment.
        if (ms === at) ms += 1;
      }
    }
    const from = ms;
    const last = scenes.at(-1)!.scene.stop;
    while (ms < from + END) ms = await shot((at) => (draw.card(last, 1 - ease((at - from) / 300)), draw.end([...sources], ease((at - from) / 500))), credits);
    measured.ms = ms;
    measured.took = performance.now() - started;
    return ms + 1000 / FPS;
  } finally {
    setScreen(null);
    camera.stop();
  }
}
