import type { Engine } from './engine.js';
import type { Atmosphere, LngLat, Quality, SunPosition } from './types.js';

const RAD = Math.PI / 180;
const wrap = (d: number) => ((((d + 180) % 360) + 360) % 360) - 180;

/** Years the formulas of the Sun are good for. */
const YEARS = [Date.UTC(1900, 0), Date.UTC(2100, 0)] as const;

export function moment(at: Date): number {
  const t = at instanceof Date ? at.getTime() : NaN;
  if (!(t >= YEARS[0] && t < YEARS[1])) throw new TypeError('A date from 1900 to 2099 is needed');
  return t;
}

/**
 * Where the Sun is. The formulas of low precision of the Astronomical Almanac, the same as in crates/mapengine/src/sun.rs: 0.01° from
 * 1950 to 2050. The refraction of the air, which lifts a rising Sun by half a degree, is not counted.
 */
export function sunAt(at: Date): SunPosition {
  const n = moment(at) / 86_400_000 - 10_957.5;
  const anomaly = (357.528 + 0.9856003 * n) * RAD;
  const along = (280.46 + 0.9856474 * n + 1.915 * Math.sin(anomaly) + 0.02 * Math.sin(2 * anomaly)) * RAD;
  const tilt = (23.439 - 0.0000004 * n) * RAD;
  const ascension = Math.atan2(Math.cos(tilt) * Math.sin(along), Math.cos(along)) / RAD;
  const lng = wrap(ascension - (280.46061837 + 360.98564736629 * n));
  const lat = Math.asin(Math.sin(tilt) * Math.sin(along)) / RAD;
  /** East, north, up at a place. */
  const from = (p: LngLat) => {
    if (!p.every(Number.isFinite)) throw new TypeError('A coordinate is not a finite number');
    const [hour, a, b] = [(lng - p[0]) * RAD, lat * RAD, p[1] * RAD];
    return [
      Math.cos(a) * Math.sin(hour),
      Math.sin(a) * Math.cos(b) - Math.cos(a) * Math.cos(hour) * Math.sin(b),
      Math.sin(a) * Math.sin(b) + Math.cos(a) * Math.cos(hour) * Math.cos(b),
    ] as const;
  };
  return {
    subsolar: [lng, lat],
    elevation: (p) => Math.asin(Math.min(Math.max(from(p)[2], -1), 1)) / RAD,
    azimuth: (p) => {
      const [east, north] = from(p);
      return (Math.atan2(east, north) / RAD + 360) % 360;
    },
  };
}

/** Checks a change of the atmosphere; nothing is changed when it is wrong. */
export function nextAtmosphere(old: Atmosphere, change: Partial<Atmosphere>): Atmosphere {
  const flag = (name: 'stars' | 'haze' | 'shadows') => {
    const v = change[name] ?? old[name];
    if (typeof v !== 'boolean') throw new TypeError(`${name} is true or false`);
    return v;
  };
  const next = { stars: flag('stars'), haze: flag('haze'), sun: change.sun ?? old.sun, shadows: flag('shadows') };
  if (next.sun !== 'off' && next.sun !== 'now') next.sun = new Date(moment(next.sun));
  return next;
}

/** What the engine calls the profiles; a quality is a profile as well. */
export const LEVEL: Readonly<Record<Quality, 0 | 1 | 2>> = { low: 0, auto: 1, high: 2 };

/** The background is redrawn at most every so many milliseconds. `ultra` follows the screen. */
export const pace = (q: Quality) => (q === 'high' ? 0 : 1000 / 30);

/** Nobody has touched anything for so long: the background stands still. */
export const BORED = 5 * 60_000;

interface Host {
  /** `null` while there is none to talk to. */
  engine(): Engine | null;
  wake(): void;
}

/** The sky of a map, its clock, and whether anybody looks at it. */
export class Ambience {
  private atmosphere: Atmosphere = { stars: false, haze: false, sun: 'off', shadows: false };
  private stars: Uint8Array | null = null;
  private clock: ReturnType<typeof setTimeout> | undefined;
  private rest: ReturnType<typeof setTimeout> | undefined;
  private acted = performance.now();
  private bored = false;
  private onScreen = true;
  private seen = true;
  /** A minute has passed while nobody saw the map. */
  private late = false;
  private readonly off = new AbortController();
  private readonly watcher: IntersectionObserver;

  constructor(private readonly box: HTMLElement, private readonly host: Host) {
    const { signal } = this.off;
    document.addEventListener('visibilitychange', () => this.look(), { signal });
    const act = () => {
      this.acted = performance.now();
      if (this.bored) this.arm();
    };
    for (const e of ['pointerdown', 'pointermove', 'wheel', 'keydown'] as const) document.addEventListener(e, act, { signal, capture: true, passive: true });
    this.watcher = new IntersectionObserver((all) => {
      this.onScreen = all[all.length - 1]!.isIntersecting;
      this.look();
    });
    this.watcher.observe(box);
    this.arm();
  }

  get(): Atmosphere {
    const { sun } = this.atmosphere;
    return { ...this.atmosphere, sun: sun instanceof Date ? new Date(sun) : sun };
  }

  set(change: Partial<Atmosphere>): void {
    this.atmosphere = nextAtmosphere(this.atmosphere, change);
    const engine = this.host.engine();
    if (engine) this.push(engine);
    this.tick();
    this.host.wake();
  }

  /** The Sun of a show: it moves with every frame, and nothing else changes. */
  shineAt(at: Date): void {
    const { sun } = this.atmosphere;
    if (!(sun instanceof Date)) return this.set({ sun: at });
    this.atmosphere.sun = new Date(moment(at));
    const engine = this.host.engine();
    if (engine) this.shine(engine);
    this.host.wake();
  }

  /** Everything again, for a new engine as well. */
  push(e: Engine): void {
    const { stars, haze, sun, shadows } = this.atmosphere;
    e.set_background(this.seen);
    e.set_sky(stars || haze || sun !== 'off', haze, stars);
    this.shine(e);
    // Without a Sun nothing would be seen of them.
    e.set_shadows(shadows && sun !== 'off');
    if (!stars) return;
    if (this.stars) return e.set_stars(this.stars);
    // Only a map with stars pays for them.
    void import('./stars.js').then(({ STARS }) => {
      this.stars = Uint8Array.from(atob(STARS), (c) => c.charCodeAt(0));
      const engine = this.host.engine();
      if (!engine || !this.atmosphere.stars || this.off.signal.aborted) return;
      engine.set_stars(this.stars);
      this.host.wake();
    }, (err: unknown) => console.error('The stars did not load', err));
  }

  private shine(e: Engine): void {
    const { sun } = this.atmosphere;
    e.set_sun((sun instanceof Date ? sun.getTime() : Date.now()) / 1000, sun !== 'off');
  }

  /** The Sun that follows the clock moves once a minute, a quarter of a degree. */
  private tick(): void {
    clearTimeout(this.clock);
    if (this.atmosphere.sun !== 'now' || this.off.signal.aborted) return;
    this.clock = setTimeout(() => {
      this.late = true;
      this.catchUp();
      this.tick();
    }, 60_000 - (Date.now() % 60_000) + 20);
  }

  private catchUp(): void {
    const engine = this.host.engine();
    if (!this.late || !engine || document.hidden || !this.onScreen) return;
    this.late = false;
    if (this.atmosphere.sun !== 'now') return;
    this.shine(engine);
    this.host.wake();
  }

  /** Waits for the end of the five minutes. */
  private arm(): void {
    clearTimeout(this.rest);
    this.bored = false;
    const left = BORED - (performance.now() - this.acted);
    if (left > 0) this.rest = setTimeout(() => this.arm(), left);
    // A screen on the wall is watched by people who touch nothing.
    else if (document.fullscreenElement?.contains(this.box)) this.rest = setTimeout(() => this.arm(), 10_000);
    else this.bored = true;
    this.look();
  }

  private look(): void {
    const seen = !document.hidden && this.onScreen && !this.bored;
    this.catchUp();
    if (seen === this.seen) return;
    this.seen = seen;
    this.host.engine()?.set_background(seen);
    this.host.wake();
  }

  close(): void {
    this.off.abort();
    this.watcher.disconnect();
    clearTimeout(this.clock);
    clearTimeout(this.rest);
  }
}
