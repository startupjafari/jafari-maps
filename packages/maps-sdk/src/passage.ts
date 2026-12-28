import type { Led } from './bodysky.js';
import type { Engine } from './engine.js';
import type { Pose } from './play.js';

/** A longer step of the clock is a pause of the machine, not of the way: the movement waits for it, ms. */
const STEP = 50;
/** The way between two whole globes, and what every zoom to the ground adds, ms. */
const WAY = 2800;
const ZOOM = 240;
/** The movement waits so long for the second engine: to start one stops the page for a moment, ms. */
const PATIENCE = 1200;
/** The ball takes the look of the globe of its own map, ms, from this part of the way. */
const DRESS = 700;
const DRESS_FROM = 0.5;
/** ... and the map waits for that picture no longer than this, ms. */
const SITTING = 1500;
/** The second map comes out over the ball that looks like it, or over the first map when nothing moves, ms. */
const VEIL = 350;
const DISSOLVE = 200;
/** What has loaded after so long is enough, and nothing after so long is a failure, ms. */
const ENOUGH = 10_000;
const TOO_LATE = 30_000;

/** Part of the way after a part of the time: neither the speed nor its change ever jumps, and in between the speed is even. */
export function glide(t: number): number {
  const ramp = 0.4;
  const off = (u: number) => ramp * (u ** 3 - u ** 4 / 2);
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  const way = t < ramp ? off(t / ramp) : t > 1 - ramp ? 1 - ramp - off((1 - t) / ramp) : t - ramp / 2;
  return way / (1 - ramp);
}

/** Of a change that nothing carries: soft at both ends. */
const eased = (t: number): number => t * t * (3 - 2 * t);

/** The map that comes, while nobody sees it. */
export interface Arrival {
  /** `null` while it starts. */
  engine(): Engine | null;
  /** It has drawn something: what takes the machine long is over. */
  begun(): boolean;
  loaded(): boolean;
  /** Its globe as a picture for the ball: asked for once, when it has loaded. */
  portrait(): 'none' | 'coming' | 'there';
  /** While the other map moves this one draws seldom. */
  calm(on: boolean): void;
  veil(opacity: number): void;
}

export interface Departure {
  engine(): Engine;
  wake(): void;
  /** Its camera; every number is known. */
  from: Pose;
  /** Where the globe of the other map is expected to be, until that map tells it. */
  guess: readonly number[];
  /** Nothing moves: the user wants that, or a plane is on the screen. */
  still: boolean;
}

export type End = 'there' | 'back' | 'failed';

/** Leads two maps through one movement of the camera. */
export class Crossing implements Led {
  /** Never used: a way has no answer of a show. */
  readonly done: Promise<'finished' | 'stopped'>;
  readonly end: Promise<End>;
  private finish!: (how: End) => void;
  private over = false;
  private homeward = false;
  private failed = false;
  private last: number | null = null;
  private waited = 0;
  /** Parts of the way and of the change of maps, 0..1. */
  private gone = 0;
  private shown = 0;
  /** How much the ball looks like the globe of the other map, 0..1, and how long it has waited for that. */
  private dressed = 0;
  private sat = 0;
  /** Since the way was asked for, by the clock of the wall. */
  private began: number | null = null;
  private readonly aim: number[];
  private readonly ms: number;

  constructor(private readonly a: Departure, private readonly b: Arrival) {
    this.end = new Promise((r) => (this.finish = r));
    this.done = this.end.then((e) => (e === 'there' ? 'finished' : 'stopped'));
    this.aim = [...a.guess];
    this.ms = a.still ? 0 : WAY + ZOOM * Math.min(a.engine().passage_depth(Float64Array.from(a.from)), 10);
    if (a.still) this.gone = 1;
    a.wake();
  }

  back(): void {
    if (this.over) return;
    this.homeward = true;
    this.a.wake();
  }

  /** The second map cannot be shown. */
  fail(): void {
    this.failed = true;
    this.back();
  }

  /** Something else takes the camera: the first map is there at once. */
  stop(): void {
    this.leave('back');
  }

  /** A way does not stand still. */
  pause(): void {}
  resume(): void {}

  step(now: number): void {
    if (this.over) return;
    const ms = this.last === null ? 0 : Math.min(Math.max(now - this.last, 0), STEP);
    this.last = now;
    this.began ??= now;
    this.waited += ms;
    const veil = this.a.still ? DISSOLVE : VEIL;
    this.b.calm(!this.homeward && !this.a.still && this.gone > 0 && this.gone < 1);
    if (this.homeward) {
      if (this.dressed > 0) this.dress(this.dressed - ms / DRESS);
      if (this.shown > 0) this.show(this.shown - ms / veil);
      else if (!this.a.still && this.gone > 0) this.move(this.gone - ms / this.ms, ms);
      else return this.leave(this.failed ? 'failed' : 'back');
    } else if (this.gone < 1) {
      if (this.gone > 0 || this.b.begun() || now - this.began > PATIENCE) this.move(this.gone + ms / this.ms, ms);
      if (this.gone > DRESS_FROM && this.ready() && this.b.portrait() === 'there') this.dress(this.dressed + ms / DRESS);
    } else if (this.shown > 0 || (this.ready() && this.settled(ms) && this.alike(ms))) {
      this.show(this.shown + ms / veil);
      if (this.shown >= 1) return this.leave('there');
    } else if (this.waited > TOO_LATE) {
      this.fail();
    }
    this.a.wake();
  }

  private ready(): boolean {
    return this.b.loaded() || (this.waited > ENOUGH && (this.b.engine()?.tile_count() ?? 0) > 0);
  }

  /** The ball looks like the globe that takes its place, or there is no picture of that. */
  private alike(ms: number): boolean {
    if (this.a.still || this.dressed >= 1) return true;
    const p = this.b.portrait();
    if (p === 'none') return true;
    if (p === 'there') this.dress(this.dressed + ms / DRESS);
    else if ((this.sat += ms) > SITTING) return true;
    return false;
  }

  private dress(k: number): void {
    this.dressed = Math.min(Math.max(k, 0), 1);
    this.a.engine().show_arrival(eased(this.dressed));
  }

  /** The other map may have said late where its globe is. */
  private settled(ms: number): boolean {
    if (this.a.still) return true;
    const to = this.b.engine()?.globe();
    if (to?.length !== this.aim.length || to.every((v, i) => Math.abs(v - this.aim[i]!) < 0.01)) return true;
    this.move(1, ms);
    return false;
  }

  private show(k: number): void {
    this.shown = Math.min(Math.max(k, 0), 1);
    this.b.veil(eased(this.shown));
  }

  private move(k: number, ms: number): void {
    this.gone = Math.min(Math.max(k, 0), 1);
    const to = this.b.engine()?.globe();
    if (to?.length === this.aim.length) {
      const part = 1 - Math.exp(-ms / 60);
      for (let i = 0; i < to.length; i++) {
        const left = to[i]! - this.aim[i]!;
        this.aim[i] = Math.abs(left) < 0.005 ? to[i]! : this.aim[i]! + left * part;
      }
    }
    const e = this.a.engine();
    e.passage(Float64Array.from(this.a.from), Float64Array.from(this.aim), glide(this.gone));
    // It is drawn when it has moved; to wait there takes no frames.
    if (this.gone >= 1) e.rest();
  }

  private leave(how: End): void {
    if (this.over) return;
    this.over = true;
    if (how !== 'there' && !this.a.still) this.a.engine().leave_passage(Float64Array.from(this.a.from));
    this.finish(how);
  }
}
