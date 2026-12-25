import type { LngLat } from '@jafari/maps';
import type { ElevationProfile } from '../../lib/api';
import { walker } from '../route/profile';

/* The server draws up the profile of a route itself, but for a free line it only tells the heights of points.
 * Here is the same reckoning as in crates/maps-server/src/terrain.rs, so a route and a line along it agree;
 * docs/API.md, "Высоты", says why the numbers are these. */

/** Metres between the samples: that of the source data. */
const STEP = 30;
/** Points in one request, the limit of the server, and requests for one line. */
export const PER_REQUEST = 512;
const REQUESTS = 4;
/** Points of the drawing. */
const POINTS = 200;
/** Heights are averaged this far to both sides, metres. */
const SMOOTH = 100;
/** A smaller rise or fall is not told from the noise of the model, metres. */
const THRESHOLD = 10;
/** The slope is that of a stretch at least this long, metres: on a shorter one the noise is steeper than the hills. */
const SLOPE_OVER = 200;

type Heights = readonly (number | null)[];

/** Evenly spaced points of a line `length` metres long, both ends included. */
export function samples(line: readonly LngLat[], length: number): { step: number; points: LngLat[] } {
  const n = Math.max(2, Math.min(PER_REQUEST * REQUESTS, Math.ceil(length / STEP) + 1));
  const at = walker(line);
  return { step: length / (n - 1), points: Array.from({ length: n }, (_, i) => at(i / (n - 1))) };
}

/** Are the samples as close as the model itself? On a long line they are not, and short climbs fall between them. */
export const isFine = (step: number) => step <= STEP;

/** Stretches of known heights: the first index and the values. */
function known(heights: Heights): { from: number; values: number[] }[] {
  const out: { from: number; values: number[] }[] = [];
  let open: number[] | null = null;
  heights.forEach((h, i) => {
    if (h === null) open = null;
    else {
      if (!open) out.push({ from: i, values: (open = []) });
      open.push(h);
    }
  });
  return out;
}

/** A moving average. Towards the ends the window shrinks evenly, so a steady slope stays as it is. */
function smooth(values: number[], step: number): number[] {
  const reach = Math.floor(SMOOTH / step);
  const sums = [0];
  for (const v of values) sums.push(sums.at(-1)! + v);
  return values.map((_, i) => {
    const r = Math.min(reach, i, values.length - 1 - i);
    return (sums[i + r + 1]! - sums[i - r]!) / (2 * r + 1);
  });
}

/** Rise and fall between turning points. A turn counts only once the height has moved away from it by the
 *  threshold, and then counts in full. */
function climb(heights: readonly number[]): [up: number, down: number] {
  let [up, down] = [0, 0];
  let [base, low, high] = [heights[0]!, heights[0]!, heights[0]!];
  let way = 0;
  for (const h of heights) {
    low = Math.min(low, h);
    high = Math.max(high, h);
    if (way >= 0 && high - h >= THRESHOLD) {
      if (way > 0) up += high - base;
      [base, low, way] = [high, h, -1];
    } else if (way <= 0 && h - low >= THRESHOLD) {
      if (way < 0) down += base - low;
      [base, high, way] = [low, h, 1];
    }
  }
  if (way > 0) up += high - base;
  if (way < 0) down += base - low;
  return [up, down];
}

export interface LineHeights {
  profile: ElevationProfile;
  /** The steepest stretch: metres of height per metre of way, up or down. `null` when every known stretch is too short. */
  steepest: { slope: number; over: number } | null;
}

/** `null`: no height is known anywhere on the line. */
export function lineHeights(raw: Heights, step: number): LineHeights | null {
  const parts = known(raw).map((p) => ({ from: p.from, values: smooth(p.values, step) }));
  if (!parts.length) return null;
  const all: (number | null)[] = raw.map(() => null);
  let [low, high] = [parts[0]!.from, parts[0]!.from];
  const span = Math.max(1, Math.ceil(SLOPE_OVER / step - 1e-6));
  let slope: number | null = null;
  for (const { from, values } of parts)
    values.forEach((h, k) => {
      const i = from + k;
      all[i] = h;
      if (h < all[low]!) low = i;
      if (h > all[high]!) high = i;
      const before = values[k - span];
      if (before !== undefined) slope = Math.max(slope ?? 0, Math.abs(h - before) / (span * step));
    });

  const n = Math.min(all.length, POINTS);
  const keep = new Set(Array.from({ length: n }, (_, i) => Math.floor((i * (all.length - 1)) / (n - 1))));
  // The thinned profile still shows the top and the bottom.
  keep.add(low).add(high);
  const shown = [...keep].sort((a, b) => a - b);
  const [up, down] = climb(parts.flatMap((p) => p.values));
  return {
    profile: {
      distance: shown.map((i) => i * step),
      height: shown.map((i) => all[i]!),
      ascent: Math.round(up),
      descent: Math.round(down),
      min: Math.round(all[low]!),
      max: Math.round(all[high]!),
    },
    steepest: slope === null ? null : { slope, over: span * step },
  };
}
