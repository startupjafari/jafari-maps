import type { Led } from './bodysky.js';
import type { Engine } from './engine.js';
import { type Pose, soft } from './play.js';

/** A longer step of the clock is the start of the second engine, not of the way: the movement waits for it, ms. */
const STEP = 50;
/** The way between two whole globes, and what every zoom to the ground adds, ms. */
const WAY = 2400;
const ZOOM = 220;
/** The second map comes out over the ball that looks like it, or over the first map when nothing moves, ms. */
const VEIL = 350;
const DISSOLVE = 200;
/** What has loaded after so long is enough, and nothing after so long is a failure, ms. */
const ENOUGH = 10_000;
const TOO_LATE = 30_000;

/** The map that comes, while nobody sees it. */
export interface Arrival {
  /** `null` while it starts. */
  engine(): Engine | null;
  loaded(): boolean;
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
    this.waited += ms;
    const veil = this.a.still ? DISSOLVE : VEIL;
    if (this.homeward) {
      if (this.shown > 0) this.show(this.shown - ms / veil);
      else if (!this.a.still && this.gone > 0) this.move(this.gone - ms / this.ms, ms);
      else return this.leave(this.failed ? 'failed' : 'back');
    } else if (this.gone < 1) {
      this.move(this.gone + ms / this.ms, ms);
    } else if (this.shown > 0 || (this.ready() && this.settled(ms))) {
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
    this.b.veil(this.shown);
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
    e.passage(Float64Array.from(this.a.from), Float64Array.from(this.aim), soft(this.gone));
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
