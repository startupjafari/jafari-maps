/** The microphone: records until the speaker falls silent and gives a WAV of 16 kHz. The sound goes only to the own server. */
const RATE = 16_000;
/** A little less than the server takes. */
const MOST = 28_000;
const PATIENCE = 8_000;
const SILENCE = 1_100;
/** So long it has to be loud: a click is not a word. */
const WORD = 150;

export type Deaf = 'denied' | 'noMicrophone' | 'busy' | 'silence';
export class CannotHear extends Error {
  constructor(readonly why: Deaf) {
    super(why);
  }
}

/** Tells speech from the noise of a room by loudness alone. */
export class Ear {
  /** The noise: falls at once, grows slowly, so that a word is not taken for it. */
  private floor = 0.02;
  private began: number | null = null;
  private loudSince: number | null = null;
  private last = 0;
  private start: number | null = null;

  hears(level: number, now: number): 'wait' | 'speech' | 'end' | 'nothing' {
    this.start ??= now;
    this.floor = level < this.floor ? level : this.floor + (level - this.floor) * 0.004;
    const loud = level > Math.max(0.01, this.floor * 2.6);
    this.loudSince = loud ? (this.loudSince ?? now) : null;
    if (loud && now - this.loudSince! >= WORD) this.began ??= this.loudSince;
    if (loud) this.last = now;
    if (now - this.start >= MOST) return this.began === null ? 'nothing' : 'end';
    if (this.began === null) return now - this.start >= PATIENCE ? 'nothing' : 'wait';
    return now - this.last >= SILENCE ? 'end' : 'speech';
  }
}

export function wavOf(samples: Float32Array, rate: number): ArrayBuffer {
  const v = new DataView(new ArrayBuffer(44 + samples.length * 2));
  const word = (at: number, s: string) => [...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
  word(0, 'RIFF');
  v.setUint32(4, 36 + samples.length * 2, true);
  word(8, 'WAVEfmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, rate, true);
  v.setUint32(28, rate * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  word(36, 'data');
  v.setUint32(40, samples.length * 2, true);
  samples.forEach((s, i) => v.setInt16(44 + i * 2, s < 0 ? Math.max(-1, s) * 32768 : Math.min(1, s) * 32767, true));
  return v.buffer as ArrayBuffer;
}

/** Whatever the browser records (Opus, AAC) as samples of 16 kHz. */
async function plain(recorded: Blob): Promise<Blob> {
  // The context resamples while it decodes.
  const sound = await new OfflineAudioContext(1, 1, RATE).decodeAudioData(await recorded.arrayBuffer());
  const mix = new Float32Array(Math.min(sound.length, RATE * 30));
  for (let c = 0; c < sound.numberOfChannels; c++) {
    const from = sound.getChannelData(c);
    for (let i = 0; i < mix.length; i++) mix[i]! += from[i]! / sound.numberOfChannels;
  }
  return new Blob([wavOf(mix, RATE)], { type: 'audio/wav' });
}

/** Browsers give the microphone only to pages over https and to this computer. */
export const canListen = () => !!navigator.mediaDevices?.getUserMedia && typeof MediaRecorder === 'function';

let recording: AbortController | null = null;
/** What Escape does first; `false`: nobody was listening. */
export function stopListening(): boolean {
  const was = recording;
  recording = null;
  was?.abort();
  return !!was;
}
/** One recording at a time; the signal is for [`listen`] and for what is done with the sound. */
export function startListening() {
  stopListening();
  const mine = (recording = new AbortController());
  return { signal: mine.signal, over: () => recording === mine && (recording = null) };
}

export interface Listening {
  /** Ends the recording now; what was said so far is taken. */
  finish(): void;
  sound: Promise<Blob>;
}

/** Throws [`CannotHear`]; `signal` ends it without a result. `onLevel`: 0–1 for the picture, and whether speech has begun. */
export async function listen(signal: AbortSignal, onLevel: (level: number, speech: boolean) => void): Promise<Listening> {
  const asked = navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
  const off = (s: MediaStream) => s.getTracks().forEach((t) => t.stop());
  const stream = await new Promise<MediaStream>((resolve, reject) => {
    // The question of the browser may stay open: who has left it does not wait.
    signal.addEventListener('abort', () => reject(signal.reason as Error), { once: true });
    asked.then(
      (s) => (signal.aborted ? off(s) : resolve(s)),
      (e: unknown) => {
        const name = e instanceof DOMException ? e.name : '';
        reject(new CannotHear(name === 'NotAllowedError' || name === 'SecurityError' ? 'denied' : name === 'NotFoundError' || name === 'OverconstrainedError' ? 'noMicrophone' : 'busy'));
      },
    );
  });
  const context = new AudioContext();
  void context.resume();
  const meter = context.createAnalyser();
  meter.fftSize = 2048;
  context.createMediaStreamSource(stream).connect(meter);
  const recorder = new MediaRecorder(stream);
  const parts: Blob[] = [];
  recorder.ondataavailable = (e) => parts.push(e.data);
  let finish = () => {};
  const sound = new Promise<Blob>((resolve, reject) => {
    const ear = new Ear();
    const wave = new Float32Array(meter.fftSize);
    let heard = false;
    let why: Error | null = null;
    const end = (error: Error | null) => {
      if (recorder.state === 'inactive') return;
      why = error;
      recorder.stop();
    };
    // A timer, not frames: the planet may take all of them.
    const id = setInterval(() => {
      meter.getFloatTimeDomainData(wave);
      const level = Math.sqrt(wave.reduce((s, x) => s + x * x, 0) / wave.length);
      const what = ear.hears(level, performance.now());
      heard ||= what === 'speech';
      onLevel(Math.min(1, Math.max(0, 1 + Math.log10(Math.max(level, 1e-4)) / 2.4)), heard);
      if (what === 'end') end(null);
      if (what === 'nothing') end(new CannotHear('silence'));
    }, 50);
    const leave = () => end(signal.reason as Error);
    signal.addEventListener('abort', leave, { once: true });
    finish = () => end(heard ? null : new CannotHear('silence'));
    recorder.onerror = () => end(new CannotHear('busy'));
    recorder.onstop = () => {
      clearInterval(id);
      signal.removeEventListener('abort', leave);
      off(stream);
      void context.close();
      if (why) reject(why);
      else plain(new Blob(parts, { type: recorder.mimeType })).then(resolve, () => reject(new CannotHear('busy')));
    };
    recorder.start();
  });
  return { finish: () => finish(), sound };
}
