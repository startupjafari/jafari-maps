import type { LngLat } from '@jafari/maps';
import { haversine } from '../../lib/geo';
import type { Fix } from '../command/tracks';

/* What a track of an own device tells: how far, how long it stood, when it came into a place and left it. Only from points that came. */

/** A receiver that stands still wanders: a move smaller than this is none, m. */
const STILL = 40;
/** Shorter than this is a traffic light and not a stop, ms. */
const STOP = 5 * 60_000;

export interface Stand {
  at: LngLat;
  from: number;
  to: number;
}
export interface Sum {
  metres: number;
  stands: Stand[];
  /** Milliseconds. */
  standing: number;
  moving: number;
  /** Nothing came, and it was somewhere else afterwards: how it got there is not known. */
  silent: number;
  /** Metres a second, of points that tell it. */
  fastest: number | null;
  first: number;
  last: number;
}

export function sumOf(segments: readonly (readonly Fix[])[]): Sum | null {
  const all = segments.flat();
  if (!all.length) return null;
  const breaks = new Set<Fix>(segments.map((s) => s[0]!));
  const out: Sum = { metres: 0, stands: [], standing: 0, moving: 0, silent: 0, fastest: null, first: all[0]!.at, last: all.at(-1)!.at };
  let anchor = all[0]!;
  let last = anchor;
  const end = (to: number) => {
    if (to - anchor.at >= STOP) out.stands.push({ at: anchor.position, from: anchor.at, to });
  };
  for (const p of all) {
    if (p.speed !== null) out.fastest = Math.max(out.fastest ?? 0, p.speed);
    const m = haversine(anchor.position, p.position);
    if (m > STILL) {
      end(last.at);
      // Between two parts of a track the way is not known, and it is not made up.
      if (breaks.has(p)) out.silent += p.at - last.at;
      else out.metres += m;
      anchor = p;
    }
    last = p;
  }
  end(last.at);
  out.standing = out.stands.reduce((s, x) => s + x.to - x.from, 0);
  out.moving = Math.max(0, out.last - out.first - out.standing - out.silent);
  return out;
}

export interface Visit {
  /** `null`: it was there already when the track begins. */
  in: number | null;
  /** `null`: it is there still. */
  out: number | null;
}
/** When it came into a place and left it. `slack`: so many metres past the border before it counts as gone, or a car at the border would come and go all the time. */
export function visitsOf(track: readonly Fix[], inside: (p: LngLat, slack: number) => boolean, slack = 50): Visit[] {
  const out: Visit[] = [];
  let now: Visit | null = null;
  for (const [i, p] of track.entries()) {
    if (!now && inside(p.position, 0)) {
      now = { in: i ? p.at : null, out: null };
      out.push(now);
    } else if (now && !inside(p.position, slack)) {
      now.out = p.at;
      now = null;
    }
  }
  return out;
}

/** Metres from a place to a line. The earth is flat for so short a way. */
export function fromLine(p: LngLat, line: readonly LngLat[]): number {
  const k = Math.cos((p[1] * Math.PI) / 180);
  let best = Infinity;
  for (let i = 1; i < line.length; i++) {
    const [ax, ay] = [(line[i - 1]![0] - p[0]) * k, line[i - 1]![1] - p[1]];
    const [bx, by] = [(line[i]![0] - p[0]) * k, line[i]![1] - p[1]];
    const [dx, dy] = [bx - ax, by - ay];
    const long = dx * dx + dy * dy;
    const s = long ? Math.min(1, Math.max(0, -(ax * dx + ay * dy) / long)) : 0;
    best = Math.min(best, Math.hypot(ax + dx * s, ay + dy * s));
  }
  return best * 111_320;
}
