import type { Engine } from './engine.js';
import type { Camera, Playback, Shot } from './types.js';
import { within } from './checks.js';

/** A camera as the engine takes it: longitude, latitude, zoom, bearing, pitch. */
export type Pose = readonly [number, number, number, number, number];

export interface PlayOptions {
  /** After the last shot comes the first one again. */
  loop?: boolean;
  /** The camera sets off to this shot, counted from 0. */
  onShot?(index: number): void;
}

/** Shots that change nothing for so long are not a show. */
const MOST = 1000;
const HOUR = 3_600_000;
/** The Sun moves across the sky between two shots of one day; to another day it jumps, otherwise nights would flicker by. */
const DAY = 24 * HOUR;
/** One degree of an orbit takes this long unless the shot says for how long it stays, ms. */
const DEGREE = 80;
/** With `prefers-reduced-motion` places follow each other without a flight: each stays at least so long, ms. */
const GLANCE = 1000;
/** A longer step of the clock is a pause of the browser, not of the show, ms. */
const STEP = 250;

/** What is wrong is a `TypeError` before anything moves. */
export function checkShots(shots: readonly Shot[], o: PlayOptions, year: (at: Date) => number): Shot[] {
  if (!Array.isArray(shots) || !shots.length || shots.length > MOST) throw new TypeError(`A show has from 1 to ${MOST} shots`);
  if (o.onShot !== undefined && typeof o.onShot !== 'function') throw new TypeError('onShot is a function');
  return shots.map((s: Shot, i) => {
    const num = (name: 'zoom' | 'bearing' | 'pitch' | 'ms' | 'hold' | 'orbit', low: number, high: number) => {
      if (s[name] !== undefined) within(`shots[${i}].${name}`, s[name], low, high);
    };
    num('zoom', 0, 22);
    num('bearing', -3600, 3600);
    num('pitch', 0, 90);
    num('ms', 0, HOUR);
    num('hold', 0, HOUR);
    num('orbit', -3600, 3600);
    if (s.center !== undefined) {
      if (!Array.isArray(s.center)) throw new TypeError(`shots[${i}].center is a longitude and a latitude`);
      within(`shots[${i}].center`, s.center[0], -540, 540);
      within(`shots[${i}].center`, s.center[1], -90, 90);
    }
    if (s.sun !== undefined) year(s.sun);
    return { ...s, ...(s.center && { center: [...s.center] }), ...(s.sun && { sun: new Date(s.sun) }) };
  });
}

export interface Stage {
  engine(): Engine;
  camera(): Camera;
  reduced(): boolean;
  /** Where the Sun of the map stands; `null` when it follows the clock or is off. */
  sun(): Date | null;
  shine(at: Date): void;
  wake(): void;
  /** `performance.now()`, or the clock of a recording. */
  now?(): number;
}

/** Sets off and arrives softly, even between. */
export function soft(t: number): number {
  const ramp = 0.15;
  const area = 1 - ramp;
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  if (t < ramp) return t ** 2 / (2 * ramp) / area;
  if (t > 1 - ramp) return 1 - (1 - t) ** 2 / (2 * ramp) / area;
  return (t - ramp / 2) / area;
}

const same = (a: Pose, b: Pose) => a.every((v, i) => v === b[i]);

/** Leads the camera from shot to shot. It has a clock of its own, which stands during a pause and while nobody sees the map. */
export class Player implements Playback {
  readonly done: Promise<'finished' | 'stopped'>;
  private resolve!: (how: 'finished' | 'stopped') => void;
  private over = false;
  private index = -1;
  private way: { from: Pose; to: Pose; ms: number; sun: readonly [number, number] | null } | null = null;
  /** Of the way or of the stay, ms. */
  private spent = 0;
  private last: number | null = null;
  private paused = false;
  private pose: Pose;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly shots: readonly Shot[], private readonly o: PlayOptions, private readonly stage: Stage) {
    this.done = new Promise((r) => (this.resolve = r));
    const c = stage.camera();
    this.pose = [...c.center, c.zoom, c.bearing, c.pitch];
    this.resume(stage.engine());
    this.next();
    stage.wake();
  }

  stop(): void {
    if (this.over) return;
    // A gesture that has already taken the camera keeps it.
    if (this.stage.engine().guided()) this.stage.engine().stop();
    this.end('stopped');
  }

  pause(on: boolean): void {
    if (this.over || on === this.paused) return;
    const now = this.stage.now?.() ?? performance.now();
    if (on && !this.way && this.last !== null) this.spent += Math.max(now - this.last, 0);
    this.paused = on;
    this.last = null;
    clearTimeout(this.timer);
    if (on) this.stage.engine().rest();
    this.stage.wake();
  }

  /** The camera of a new engine is led from where the old one stood. */
  resume(e: Engine): void {
    if (this.over) return;
    e.travel(Float64Array.from(this.pose), Float64Array.from(this.pose), 1);
    e.rest();
  }

  /** Before every frame of the map. `now` is `performance.now()` or a little less. */
  step(now: number): void {
    if (this.over) return;
    const e = this.stage.engine();
    if (!e.guided()) return this.end('stopped');
    if (this.paused) return;
    const passed = this.last === null ? 0 : Math.max(now - this.last, 0);
    this.last = now;
    if (this.way) this.travel(e, Math.min(passed, STEP));
    else this.stay(e, passed);
  }

  private lead(e: Engine, from: Pose, to: Pose, k: number): void {
    e.travel(Float64Array.from(from), Float64Array.from(to), k);
  }

  private next(): void {
    if (this.index + 1 === this.shots.length && !this.o.loop) {
      this.stage.engine().stop();
      return this.end('finished');
    }
    this.index = (this.index + 1) % this.shots.length;
    const s = this.shots[this.index]!;
    const from = this.pose;
    const to: Pose = [s.center?.[0] ?? from[0], s.center?.[1] ?? from[1], s.zoom ?? from[2], s.bearing ?? from[3], s.pitch ?? from[4]];
    const usual = () => (same(from, to) ? 0 : this.stage.engine().travel_time(Float64Array.from(from), Float64Array.from(to)));
    const ms = this.stage.reduced() ? 0 : (s.ms ?? usual());
    const old = this.stage.sun();
    let sun: readonly [number, number] | null = null;
    if (s.sun) {
      const near = old && Math.abs(old.getTime() - s.sun.getTime()) <= DAY;
      if (near && ms > 0) sun = [old.getTime(), s.sun.getTime()];
      else this.stage.shine(s.sun);
    }
    this.way = { from, to, ms, sun };
    this.spent = 0;
    // The shot before may have ended on a map with nothing left to draw: it would sleep between the two.
    this.stage.wake();
    try {
      this.o.onShot?.(this.index);
    } catch (e) {
      // A listener must not stop the map.
      console.error(e);
    }
  }

  private travel(e: Engine, passed: number): void {
    const { from, to, ms, sun } = this.way!;
    this.spent += passed;
    const k = ms > 0 ? Math.min(this.spent / ms, 1) : 1;
    this.lead(e, from, to, k);
    if (sun) this.stage.shine(new Date(sun[0] + (sun[1] - sun[0]) * soft(k)));
    if (k < 1) return;
    this.pose = to;
    this.way = null;
    this.spent = 0;
    this.stay(e, 0);
  }

  private stay(e: Engine, passed: number): void {
    const s = this.shots[this.index]!;
    const reduced = this.stage.reduced();
    const orbit = reduced ? 0 : (s.orbit ?? 0);
    const final = this.index + 1 === this.shots.length && !this.o.loop;
    const hold = Math.max(s.hold ?? Math.abs(s.orbit ?? 0) * DEGREE, reduced && !final ? GLANCE : 0);
    this.spent += orbit ? Math.min(passed, STEP) : passed;
    const k = hold > 0 ? Math.min(this.spent / hold, 1) : 1;
    if (orbit) {
      const [lng, lat, zoom, bearing, pitch] = this.pose;
      const turned: Pose = [lng, lat, zoom, bearing + orbit * soft(k), pitch];
      this.lead(e, turned, turned, 1);
      if (k === 1) this.pose = turned;
    } else e.rest();
    if (k === 1) return this.next();
    clearTimeout(this.timer);
    // A camera that stands needs no frames until it is time to go on.
    if (!orbit) this.timer = setTimeout(() => this.stage.wake(), hold - this.spent);
  }

  private end(how: 'finished' | 'stopped'): void {
    this.over = true;
    clearTimeout(this.timer);
    this.resolve(how);
  }
}
