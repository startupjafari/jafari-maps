import { moment } from './atmosphere.js';
import { within } from './checks.js';
import type { Engine } from './engine.js';
import { type Pose, type Stage, soft } from './play.js';
import type { BodyInSky, LngLat, Playback, SunVector, Waypoint } from './types.js';

const MOST = 10_000;
/** A longer step of the clock is a pause of the browser, ms. */
const STEP = 250;

const spot = (name: string, p: LngLat): LngLat => {
  if (!Array.isArray(p)) throw new TypeError(`${name} is a longitude and a latitude`);
  return [within(name, p[0], -540, 540), within(name, p[1], -90, 90)];
};

/** The Sun over another body, shadows of its mountains and what stands on its sky. Kept for a new engine. */
export class BodySky {
  private sun: { at: LngLat; time: number } | null = null;
  private shadows = false;
  private readonly bodies = new Map<string, BodyInSky>();

  /** `id` is that of the body of the map. */
  constructor(private readonly id: string) {}

  setSun(v: SunVector | null): void {
    this.sun = v && { at: spot('subsolar', v.subsolar), time: v.time === undefined ? NaN : moment(v.time) / 1000 };
  }

  setShadows(on: boolean): void {
    if (typeof on !== 'boolean') throw new TypeError('Shadows are on: true or false');
    this.shadows = on;
  }

  /** `null` takes all of them away. */
  setBody(b: BodyInSky | null): void {
    if (!b) return this.bodies.clear();
    if (typeof b.id !== 'string' || !b.id) throw new TypeError('A body has an id');
    const next: BodyInSky = {
      id: b.id,
      subpoint: spot('subpoint', b.subpoint),
      angularSize: within('angularSize', b.angularSize, 0, 90),
      phase: within('phase', b.phase, 0, 1),
      ...(b.distance !== undefined && { distance: within('distance', b.distance, 1, 1e15) }),
    };
    this.bodies.clear();
    this.bodies.set(b.id, next);
  }

  pushSun(e: Engine): void {
    const [lng, lat] = this.sun?.at ?? [NaN, NaN];
    e.set_sun_vector(this.id, lng, lat, this.sun?.time ?? NaN);
  }

  /** `old`: ids that the engine may still have. */
  pushBodies(e: Engine, old: readonly string[] = []): void {
    for (const id of old) if (!this.bodies.has(id)) e.remove_body_in_sky(id);
    for (const [id, b] of this.bodies) e.set_body_in_sky(id, b.subpoint[0], b.subpoint[1], b.angularSize, b.phase, b.distance ?? NaN);
  }

  ids(): string[] {
    return [...this.bodies.keys()];
  }

  push(e: Engine): void {
    this.pushSun(e);
    e.set_relief_shadows(this.shadows);
    this.pushBodies(e);
  }
}

/** Three numbers for every point. */
export function flatPath(path: readonly Waypoint[]): Float64Array {
  if (!Array.isArray(path) || path.length < 2 || path.length > MOST) throw new TypeError(`A flight has from 2 to ${MOST} points`);
  return Float64Array.from(path.flatMap((p: Waypoint, i) => [...spot(`path[${i}].position`, p.position), within(`path[${i}].altitude`, p.altitude, 1, 1e7)]));
}

/** A show that the map leads frame by frame. */
export interface Led extends Playback {
  step(now: number): void;
  resume(e: Engine): void;
}

/** Goes to the beginning of a way over the ground and along it. Like `Player` it has a clock of its own. */
export class Flyover implements Led {
  readonly done: Promise<'finished' | 'stopped'>;
  private resolve!: (how: 'finished' | 'stopped') => void;
  private over = false;
  private paused = false;
  private last: number | null = null;
  private spent = 0;
  private readonly from: Pose;
  private readonly start: Pose;
  /** Of the way to the beginning and of the flight, ms. */
  private readonly near: number;
  private readonly ms: number;

  constructor(private readonly path: Float64Array, private readonly stage: Stage) {
    this.done = new Promise((r) => (this.resolve = r));
    const e = stage.engine();
    const c = stage.camera();
    this.from = [...c.center, c.zoom, c.bearing, c.pitch];
    const start = e.flight_start(path);
    this.start = start.length === 5 ? (Array.from(start) as unknown as Pose) : this.from;
    const still = stage.reduced();
    this.near = still ? 0 : e.travel_time(Float64Array.from(this.from), Float64Array.from(this.start));
    this.ms = still ? 0 : e.flight_time(path);
    this.resume(e);
    stage.wake();
  }

  /** How much of the flight itself is behind, 0..1. */
  private part(): number {
    return this.ms > 0 ? Math.min(Math.max(this.spent - this.near, 0) / this.ms, 1) : 1;
  }

  private lead(e: Engine): void {
    if (this.spent < this.near) e.travel(Float64Array.from(this.from), Float64Array.from(this.start), this.spent / this.near);
    else e.fly_over(this.path, soft(this.part()));
  }

  resume(e: Engine): void {
    if (this.over) return;
    this.lead(e);
    if (this.paused) e.rest();
  }

  step(now: number): void {
    if (this.over) return;
    const e = this.stage.engine();
    if (!e.guided()) return this.end('stopped');
    if (this.paused) return;
    this.spent += this.last === null ? 0 : Math.min(Math.max(now - this.last, 0), STEP);
    this.last = now;
    this.lead(e);
    if (this.spent < this.near + this.ms) return;
    e.stop();
    this.end('finished');
  }

  pause(on: boolean): void {
    if (this.over || on === this.paused) return;
    this.paused = on;
    this.last = null;
    if (on) this.stage.engine().rest();
    this.stage.wake();
  }

  stop(): void {
    if (this.over) return;
    if (this.stage.engine().guided()) this.stage.engine().stop();
    this.end('stopped');
  }

  private end(how: 'finished' | 'stopped'): void {
    this.over = true;
    this.resolve(how);
  }
}
