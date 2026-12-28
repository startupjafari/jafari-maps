import type { LngLat } from '@jafari/maps';
import type { Route, Step } from './api';
import { distance } from './geo';

/* Following a route: where on it the traveller is, how much is left, and whether it is time to ask
 * for another one. The same rules and numbers as crates/routing/src/track.rs, described in
 * docs/ROUTING.md: change both together. */

/** One reading of a satellite receiver. */
export interface Fix {
  position: LngLat;
  /** Direction of movement, degrees clockwise from north. */
  bearing?: number | null;
  /** Metres per second. */
  speed?: number | null;
  /** Radius of the likely error, metres. */
  accuracy?: number | null;
}

/** `doubtful`: beside the route or against it, but it may still be an error of the receiver. */
export type Status = 'on_route' | 'doubtful' | 'off_route' | 'arrived';

export interface Progress {
  status: Status;
  /** Nearest place of the route. */
  position: LngLat;
  /** Metres from the route. */
  deviation: number;
  /** Point of the geometry behind the traveller. */
  geometryIndex: number;
  /** Metres and seconds to the end of the route. */
  distanceLeft: number;
  durationLeft: number;
  leg: number;
  /** The step being travelled; the manoeuvre ahead belongs to the next one. */
  step: number;
  /** Metres to the next manoeuvre. */
  stepLeft: number;
  /** Doubtful fixes in a row; carried from one call to the next. */
  doubts: number;
}

/** Fixes in a row that must disagree with the route. */
const DOUBTS = 3;
/** A fix this many tolerances away needs no confirmation. */
const FAR = 4;
/** Metres from the route that are always forgiven. */
const TOLERANCE = 25;
/** Below this speed (m/s) the bearing of a receiver is noise. */
const MOVING = 2;
/** Movement against the route, degrees. */
const AGAINST = 110;
/** Metres before the end that count as the end. */
const ARRIVAL = 20;

const EARTH_RADIUS = 6_371_008.8;
const rad = Math.PI / 180;
const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
/** Degrees between two directions, 0 to 180. */
const turn = (a: number, b: number) => Math.abs(((((a - b + 180) % 360) + 360) % 360) - 180);

/** Initial bearing of the great circle. */
function heading(a: LngLat, b: LngLat): number {
  const [la, lb, dl] = [a[1] * rad, b[1] * rad, (b[0] - a[0]) * rad];
  return Math.atan2(Math.sin(dl) * Math.cos(lb), Math.cos(la) * Math.sin(lb) - Math.sin(la) * Math.cos(lb) * Math.cos(dl)) / rad;
}

/** The direction a receiver tells, when it means anything. */
export const movement = (f: Fix): number | null =>
  typeof f.bearing === 'number' && Number.isFinite(f.bearing) && (f.speed == null || f.speed >= MOVING) ? f.bearing : null;

interface Place {
  index: number;
  along: number;
  away: number;
  position: LngLat;
}

export class Tracker {
  readonly #line: readonly LngLat[];
  /** Metres from the start to every point. */
  readonly #at: number[] = [0];
  readonly #steps: { leg: number; step: number; index: number; duration: number }[];

  private constructor(route: Pick<Route, 'geometry'>, steps: { leg: number; step: number; index: number; duration: number }[]) {
    this.#line = route.geometry;
    this.#steps = steps;
    for (let i = 1; i < this.#line.length; i++) this.#at.push(this.#at[i - 1]! + distance(this.#line[i - 1]!, this.#line[i]!));
  }

  /** `null` when the route has no line to follow. */
  static of(route: { geometry: LngLat[]; legs: { steps: Pick<Step, 'geometry_index' | 'duration'>[] }[] }): Tracker | null {
    if (route.geometry.length < 2) return null;
    const last = route.geometry.length - 1;
    const steps = route.legs.flatMap((l, leg) => l.steps.map((s, step) => ({ leg, step, index: Math.min(s.geometry_index, last), duration: s.duration })));
    return steps.length ? new Tracker(route, steps) : null;
  }

  /** Metres of the route. */
  get length() {
    return this.#at.at(-1)!;
  }

  /** Where the fix puts the traveller. `last` is the previous answer for this route, `null` for the first fix. */
  follow(fix: Fix, last: Progress | null): Progress {
    const [lon, lat] = fix.position;
    // Written so that NaN fails too.
    const real = Math.abs(lon) <= 180 && Math.abs(lat) <= 90;
    if (!real && last) return last; // Not a position: nothing has been learnt.
    const tolerance = Math.max(TOLERANCE, clamp(fix.accuracy || 0, 0, 100));
    const bearing = movement(fix);
    const place = this.#nearest(fix.position, bearing, last, tolerance);
    // Near a corner either street will do.
    const against = bearing !== null && this.#directions(place, tolerance).every((d) => turn(d, bearing) > AGAINST);
    const left = this.length - place.along;
    const near = place.away <= tolerance;
    const doubts = near && !against ? 0 : (last?.doubts ?? 0) + 1;
    const status: Status =
      near && left <= ARRIVAL
        ? 'arrived'
        : doubts === 0
          ? 'on_route'
          : real && (doubts >= DOUBTS || place.away > tolerance * FAR)
            ? 'off_route'
            : 'doubtful';
    // The last step that has begun; the arrival itself has no length.
    const begun = this.#steps.findIndex((s) => this.#at[s.index]! > place.along + 0.01);
    const k = Math.max(1, begun < 0 ? this.#steps.length : begun) - 1;
    const start = (i: number) => (this.#steps[i] ? this.#at[this.#steps[i].index]! : this.length);
    const [from, to] = [start(k), start(k + 1)];
    const share = to > from ? clamp((to - place.along) / (to - from), 0, 1) : 0;
    const now = this.#steps[k]!;
    return {
      status,
      position: place.position,
      deviation: place.away,
      geometryIndex: place.index,
      distanceLeft: left,
      durationLeft: this.#steps.slice(k + 1).reduce((s, x) => s + x.duration, 0) + now.duration * share,
      leg: now.leg,
      step: now.step,
      stepLeft: Math.max(0, to - place.along),
      doubts,
    };
  }

  /** The nearest place of the route. Routes cross and repeat themselves, so among places about equally near
   *  the one that fits the direction of movement and lies ahead of the last known place is taken. */
  #nearest(p: LngLat, bearing: number | null, last: Progress | null, tolerance: number): Place {
    const before = last && this.length - last.distanceLeft;
    const y = EARTH_RADIUS * rad;
    const x = y * Math.cos(p[1] * rad);
    let cost = Infinity;
    // All points are the same, or the fix is not a position.
    let best: Place = { index: 0, along: 0, away: Number.MAX_VALUE, position: this.#line[0]! };
    for (let i = 0; i + 1 < this.#line.length; i++) {
      const [a, b] = [this.#line[i]!, this.#line[i + 1]!];
      const [ax, ay] = [(a[0] - p[0]) * x, (a[1] - p[1]) * y];
      const [dx, dy] = [(b[0] - p[0]) * x - ax, (b[1] - p[1]) * y - ay];
      const len = dx * dx + dy * dy;
      if (len === 0) continue;
      const t = clamp(-(ax * dx + ay * dy) / len, 0, 1);
      const away = Math.hypot(ax + t * dx, ay + t * dy);
      // Not worth the rest of the work, or not a number.
      if (!Number.isFinite(away) || away >= cost) continue;
      const along = this.#at[i]! + (this.#at[i + 1]! - this.#at[i]!) * t;
      let c = away;
      if (bearing !== null) c += tolerance * (turn(Math.atan2(dx, dy) / rad, bearing) / 180);
      if (before !== null) {
        // Going back along the route is unusual, a jump far ahead is too,
        // unless the nearer place is really elsewhere.
        const back = Math.max(0, before - along - tolerance);
        const jump = Math.max(0, along - before - 1000);
        c += tolerance * (Math.min(1, back / 50) + Math.min(1, jump / 1000));
      }
      if (c < cost) {
        cost = c;
        best = { index: i, along, away, position: [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] };
      }
    }
    return best;
  }

  /** Directions of the route within `reach` metres of a place. */
  #directions(p: Place, reach: number): number[] {
    let i = p.index;
    while (i > 0 && this.#at[i]! >= p.along - reach) i--;
    const out: number[] = [];
    for (; i + 1 < this.#line.length && this.#at[i]! <= p.along + reach; i++) {
      const [a, b] = [this.#line[i]!, this.#line[i + 1]!];
      if (a[0] !== b[0] || a[1] !== b[1]) out.push(heading(a, b));
    }
    return out;
  }
}
