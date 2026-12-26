import { type LngLat, sunAt } from '@jafari/maps';
import { FALLS, type Hour } from './judge';

/* What the hours of a forecast say. Without the network and without words. */

export const HOUR = 3_600_000;
/** An hour of the forecast with what else it knows. */
export interface Sky extends Hour {
  dew: number | null;
  /** Water in the snow that lies, mm. */
  lies: number | null;
}
/** From one hour of the model to the next; what falls is of the whole of it. */
export interface Span {
  from: number;
  to: number;
}
const wet = (h: Hour) => (h.rain === null ? null : h.rain >= FALLS);

export type Until =
  | { is: 'dry'; to: number }
  /** Nothing falls now, but will. */
  | { is: 'later'; begins: Span; ends: Span | null }
  /** The last interval in which it falls: it ends somewhere in it. */
  | { is: 'ends'; ends: Span; dry: number }
  | { is: 'goes'; to: number };
/** `null`: the forecast does not say. */
export function until(hours: readonly Hour[], now: number): Until | null {
  const i = hours.findIndex((h) => h.at > now);
  if (i < 1) return null;
  const span = (k: number): Span => ({ from: hours[k - 1]!.at, to: hours[k]!.at });
  const rest = hours.slice(i).map(wet);
  if (rest[0] == null) return null;
  const last = hours.at(-1)!.at;
  const start = rest.indexOf(true);
  if (start < 0) return { is: 'dry', to: last };
  const stop = rest.indexOf(false, start);
  const ends = stop < 0 ? null : span(i + stop - 1);
  if (start > 0) return { is: 'later', begins: span(i + start), ends };
  if (!ends) return { is: 'goes', to: last };
  const again = rest.indexOf(true, stop);
  return { is: 'ends', ends, dry: again < 0 ? last : hours[i + again - 1]!.at };
}

export type Bad = 'rain' | 'snow' | 'wind' | 'cold' | 'hot' | 'frost';
export interface DayOf {
  /** Of the place by the Sun, days since 1970. */
  day: number;
  at: number;
  min: number;
  max: number;
  rain: number;
  gusts: number;
  bad: Bad[];
  /** The less the better. */
  cost: number;
}
/** Local time by the Sun: the borders of time zones are not known here. */
export const solar = (at: number, lon: number) => at / HOUR + lon / 15;
/** Between these hours people are outside. */
const [MORNING, EVENING] = [6, 21];
/** The days that the forecast covers, by their light hours, the best first. */
export function days(hours: readonly Hour[], lon: number, now: number, what: 'trip' | 'work'): DayOf[] {
  const by = new Map<number, Hour[]>();
  for (const h of hours) {
    const t = solar(h.at, lon);
    const hour = ((t % 24) + 24) % 24;
    if (h.at < now || hour < MORNING || hour > EVENING || h.temperature === null) continue;
    const d = Math.floor(t / 24);
    by.set(d, [...(by.get(d) ?? []), h]);
  }
  const out: DayOf[] = [];
  for (const [day, list] of by) {
    // One hour of a day that ends says nothing of the day.
    if (list.length < 2) continue;
    const t = list.map((h) => h.temperature!);
    const [min, max] = [Math.min(...t), Math.max(...t)];
    const rain = list.reduce((s, h) => s + (h.rain ?? 0), 0);
    const gusts = Math.max(...list.map((h) => h.gusts ?? h.wind ?? 0));
    const bad: Bad[] = [];
    if (rain >= (what === 'work' ? 0.5 : 1)) bad.push(max <= 1 ? 'snow' : 'rain');
    if (gusts >= (what === 'work' ? 10 : 15)) bad.push('wind');
    if (what === 'work' ? min < 5 : max < -15) bad.push(what === 'work' ? 'frost' : 'cold');
    if (max > 35) bad.push('hot');
    const comfort = what === 'work' ? Math.max(0, 5 - min) + Math.max(0, max - 30) : Math.abs((min + max) / 2 - 20) / 2;
    out.push({ day, at: list[0]!.at, min, max, rain, gusts, bad, cost: bad.length * 10 + rain * 2 + gusts / 2 + comfort });
  }
  return out.sort((a, b) => a.cost - b.cost);
}

/** Gusts in m/s from which on it is better to wait: careful everyday values, not a rule for a machine. */
export const LIMITS = { crane: 10, drone: 8, none: 5 } as const;
export interface Calm extends Span {
  gusts: number;
  rain: number;
}
/** Between hours of the forecast at both ends of which the wind stays under the limit. */
export function calms(hours: readonly Hour[], limit: number, from: number, to: number): Calm[] {
  const blows = (h: Hour) => (h.gusts === null && h.wind === null ? null : Math.max(h.gusts ?? 0, h.wind ?? 0));
  const out: Calm[] = [];
  let open: Calm | null = null;
  for (const h of hours) {
    if (h.at < from || h.at > to) continue;
    const g = blows(h);
    if (g === null || g >= limit) {
      open = null;
      continue;
    }
    if (open) {
      if (open.to === open.from) out.push(open);
      open.to = h.at;
      open.gusts = Math.max(open.gusts, g);
      open.rain += h.rain ?? 0;
    } else open = { from: h.at, to: h.at, gusts: g, rain: 0 };
  }
  return out;
}

/** The upper edge of the Sun touches the horizon when its middle is so much below it: the air bends the light. */
const EDGE = -0.833;
export interface SunDay {
  /** `null`: it does not rise or set on this day. */
  rise: number | null;
  set: number | null;
  /** Never sets rather than never rises. */
  up: boolean;
  noon: { at: number; elevation: number };
}
export const sunHeight = (at: number, p: LngLat) => sunAt(new Date(at)).elevation(p);
/** The day of the place by the Sun: from its midnight to the next one. */
export function sunDay(p: LngLat, now: number, day: number): SunDay {
  const start = (Math.floor(solar(now, p[0]) / 24) + day) * 24 * HOUR - (p[0] / 15) * HOUR;
  const step = HOUR / 6;
  const h = Array.from({ length: 145 }, (_, i) => sunHeight(start + i * step, p));
  const cross = (up: boolean) => {
    const i = h.findIndex((v, k) => k > 0 && (up ? h[k - 1]! < EDGE && v >= EDGE : h[k - 1]! >= EDGE && v < EDGE));
    if (i < 0) return null;
    let [a, b] = [start + (i - 1) * step, start + i * step];
    while (b - a > 1000) {
      const m = (a + b) / 2;
      if (sunHeight(m, p) >= EDGE === up) b = m;
      else a = m;
    }
    return b;
  };
  const top = h.indexOf(Math.max(...h));
  return { rise: cross(true), set: cross(false), up: h[top]! >= EDGE, noon: { at: start + top * step, elevation: h[top]! } };
}
/** From where the Sun shines, degrees from the north through the east. */
export function sunSide(at: number, p: LngLat): number {
  const [a, b] = [sunHeight(at, [p[0], p[1] + 0.5]), sunHeight(at, [p[0], p[1] - 0.5])];
  const k = Math.cos((p[1] * Math.PI) / 180);
  const [c, d] = [sunHeight(at, [p[0] + 0.5 / k, p[1]]), sunHeight(at, [p[0] - 0.5 / k, p[1]])];
  // It stands higher over the places that lie towards it.
  return ((Math.atan2(c - d, a - b) * 180) / Math.PI + 360) % 360;
}
/** `null`: the Sun is too low, the shadow has no end worth telling. */
export function shadow(height: number, at: number, p: LngLat): { length: number; to: number; elevation: number } | null {
  const elevation = sunHeight(at, p);
  if (elevation < 3) return null;
  return { length: height / Math.tan((elevation * Math.PI) / 180), to: (sunSide(at, p) + 180) % 360, elevation };
}

export type Slip = 'high' | 'some' | 'low' | 'none';
export type Why = 'freezes' | 'wetsnow' | 'icerain' | 'snow' | 'rime' | 'thaw';
/** How likely ice on the road is at the end of each interval. A rule of thumb of the temperature of the air: that of the road is not known. */
export function ice(hours: readonly Sky[]): { at: number; is: Slip; why: Why | null; temperature: number }[] {
  return hours.flatMap((h, i) => {
    const t = h.temperature;
    if (t === null) return [];
    const back = hours.slice(Math.max(0, i - 2), i);
    const falls = (h.rain ?? 0) >= FALLS;
    const was = back.some((b) => (b.temperature ?? -99) > 0);
    const watered = back.some((b) => (b.rain ?? 0) >= FALLS && (b.temperature ?? -99) > 0);
    const say = (is: Slip, why: Why | null) => [{ at: h.at, is, why, temperature: t }];
    if (t <= 0 && watered) return say('high', 'freezes');
    if (falls && t > -1 && t <= 1) return say('high', was || t > 0 ? 'wetsnow' : 'icerain');
    if (t <= 0 && was && (h.lies ?? 0) >= 2) return say('high', 'thaw');
    if (falls && t <= 0) return say('some', 'snow');
    if (t <= 0 && t > -15 && h.dew !== null && t - h.dew <= 1) return say('some', 'rime');
    return say(t <= 1 ? 'low' : 'none', null);
  });
}
export const SLIPS: readonly Slip[] = ['none', 'low', 'some', 'high'];

/** Upper edges of PM2.5 in µg/m³ by which advice is given: those of the US EPA of 2024 for a day. */
export const AIR_STEPS = [9, 35.4, 55.4, 125.4] as const;
export type Breath = 0 | 1 | 2 | 3 | 4;
export const breath = (pm: number) => (AIR_STEPS.findIndex((s) => pm <= s) + 5) % 5 as Breath;
export const middle = (list: readonly number[]) => {
  const s = [...list].sort((a, b) => a - b);
  return s.length % 2 ? s[(s.length - 1) / 2]! : (s[s.length / 2 - 1]! + s[s.length / 2]!) / 2;
};
