import type { ModelTime, Status } from '../../lib/catalog';

/** Two pictures of one layer: the one that is seen and the one that comes next. */
export interface Slots {
  main: 0 | 1;
  times: readonly [number | null, number | null];
}
export const NO_SLOTS: Slots = { main: 0, times: [null, null] };

/** A picture that is loaded stays where it is: the next one becomes the seen one without a new request. */
export function assign(old: Slots, at: number, ahead: number | null): Slots {
  const known = old.times.indexOf(at);
  const main = known === 0 || known === 1 ? known : old.main;
  return { main, times: main === 0 ? [at, ahead] : [ahead, at] };
}

/** Opacities of the lower and the upper picture that give together `opacity` in any moment of the change. */
export function mixed(opacity: number, t: number): { under: number; over: number } {
  const over = opacity * t;
  return { under: over >= 1 ? 0 : (opacity * (1 - t)) / (1 - over), over };
}

/** Where a moment is on a slider whose steps are the times, 0..1; the steps are not equally long. */
export function placeOf(times: readonly ModelTime[], ms: number): number | null {
  const next = times.findIndex((t) => t.at >= ms);
  if (next < 0 || times.length < 2) return null;
  const b = times[next]!.at;
  if (next === 0) return b === ms ? 0 : null;
  const a = times[next - 1]!.at;
  return (next - 1 + (ms - a) / (b - a)) / (times.length - 1);
}

const midnight = (ms: number, days = 0) => {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days).getTime();
};
/** Closer than this part of the line their dates would touch. */
const APART = 0.17;

/** Beginnings of the days of the reader along the line, as many as there is room for. */
export function daysOf(times: readonly ModelTime[]): { at: number; place: number }[] {
  const out: { at: number; place: number }[] = [];
  const last = times.at(-1);
  if (!last) return out;
  for (let day = midnight(times[0]!.at); day <= last.at && out.length < 40; day = midnight(day, 1)) {
    const place = placeOf(times, day);
    if (place !== null && place <= 0.92 && place - (out.at(-1)?.place ?? -1) >= APART) out.push({ at: day, place });
  }
  return out;
}

/** As many columns as fit on a phone. */
const COLUMNS = 4;
/** Times of one day of the reader together, in pages that are not wider than a phone. */
export function pagesOf<T extends { at: number }>(times: readonly T[]): T[][] {
  const pages: T[][] = [];
  for (const t of times) {
    const page = pages.at(-1);
    if (page && page.length < COLUMNS && midnight(page[0]!.at) === midnight(t.at)) page.push(t);
    else pages.push([t]);
  }
  return pages;
}

export interface Age {
  /** A newer run should have come long ago. */
  old: boolean;
  /** There is nothing ahead in it. */
  over: boolean;
}
/** The server says `local` of a source that is off: how old the run is, the page counts itself. */
export function ageOf(run: { issued?: number | null; freshFor?: number | null; status: Status }, last: number | null, now: number): Age {
  const over = last !== null && last < now;
  const late = run.issued != null && run.freshFor != null && now > run.issued + run.freshFor;
  return { old: over || late || run.status === 'stale' || run.status === 'unavailable', over };
}

export type Sky = 'clear' | 'partly' | 'overcast' | 'rain' | 'snow' | 'dry';
/** Less than this in an interval is not seen from a window, mm. */
const WET = 0.2;
/** What the numbers of a model look like from a window. What the model does not have is not said. */
export function skyOf({ clouds, rain, warm }: { clouds: number | null; rain: number | null; warm: number | null }): Sky[] {
  const out: Sky[] = [];
  if (clouds !== null) out.push(clouds < 25 ? 'clear' : clouds < 75 ? 'partly' : 'overcast');
  if (rain !== null) out.push(rain < WET ? 'dry' : warm !== null && warm < 0 ? 'snow' : 'rain');
  return out;
}
