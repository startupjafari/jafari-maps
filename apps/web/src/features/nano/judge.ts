import type { LngLat } from '@jafari/maps';
import type { PointForecast } from '../../lib/catalog';

/* Rules for conclusions and advice. Only what the data of the map say goes in, and a reason always comes out with the conclusion. */

const HOUR = 3_600_000;
export interface Hour {
  at: number;
  /** °C, m/s, mm in the interval that ends here, %. What the model does not say is `null`. */
  temperature: number | null;
  wind: number | null;
  gusts: number | null;
  rain: number | null;
  clouds: number | null;
}
export const hoursOf = (f: PointForecast): Hour[] =>
  f.times.map(({ at, values: v }) => ({ at, temperature: v.temperature?.value ?? null, wind: v.wind?.value ?? null, gusts: v.gusts?.value ?? null, rain: v.precipitation?.value ?? null, clouds: v.clouds?.value ?? null }));

export interface Outlook {
  min: number;
  max: number;
  gusts: number;
  /** Sum, and the part of it that falls as snow, mm. */
  rain: number;
  snow: number;
  /** The least of clouds by day, %. */
  clouds: number;
}
/** The least that counts as rain or snow, mm: what is told of an hour and of the whole day goes by the same. */
export const FALLS = 0.1;
/** At or below this what falls is mostly snow. */
const SNOW = 1;
/** The least and the most of the hours; `null`: there is no temperature, so there is nothing to say. */
export function outlook(hours: readonly Hour[]): Outlook | null {
  const of = (get: (h: Hour) => number | null) => hours.flatMap((h) => get(h) ?? []);
  const t = of((h) => h.temperature);
  if (!t.length) return null;
  const fallen = (snow: boolean) => hours.reduce((s, h) => s + ((h.temperature ?? 9) <= SNOW === snow ? (h.rain ?? 0) : 0), 0);
  return { min: Math.min(...t), max: Math.max(...t), gusts: Math.max(0, ...of((h) => h.gusts ?? h.wind)), rain: fallen(true) + fallen(false), snow: fallen(true), clouds: Math.min(100, ...of((h) => h.clouds)) };
}
/** From now on for so many hours; the interval that goes on now counts. */
export const ahead = (hours: readonly Hour[], now: number, long: number) => hours.filter((h) => h.at >= now - 3 * HOUR && h.at <= now + long * HOUR);

// ------------------------------------------------------------------ dangers --
export type Rank = 'danger' | 'watch' | 'calm';
export type Danger = 'quakes' | 'fires' | 'volcanoes' | 'storms' | 'air' | 'weather';
export const DANGERS: readonly Danger[] = ['quakes', 'fires', 'volcanoes', 'storms', 'air', 'weather'];
export interface Event {
  at: LngLat;
  value: number | null;
  /** `critical` and `warning` as the rule of the source says. */
  level: 'info' | 'warning' | 'critical';
  /** To the place, km; 0 inside a country. */
  km: number;
  name: string;
}
/** `null`: the map has no such data now. That is not the same as "nothing happens". */
export type Known = { [K in Exclude<Danger, 'weather'>]: { n: number; events: readonly Event[] } | null } & { weather: Outlook | null };
export interface Finding {
  of: Danger;
  rank: Rank;
  n: number;
  /** The one the rank is given for. */
  worst: Event | null;
}

const first = (events: readonly Event[], test: (e: Event) => boolean) => events.find(test) ?? null;
export const RULES: { [K in Exclude<Danger, 'weather'>]: { [R in 'danger' | 'watch']: (e: Event) => boolean } } = {
  // A shock of 6 damages houses; from 4.5 on it is felt widely.
  quakes: { danger: (e) => (e.value ?? 0) >= 6, watch: (e) => (e.value ?? 0) >= 4.5 },
  // A weak spot may be a plant or a flare.
  fires: { danger: (e) => e.level !== 'info' && e.km <= 20, watch: () => true },
  volcanoes: { danger: (e) => e.km <= 100, watch: () => true },
  storms: { danger: (e) => e.km <= 500, watch: () => true },
  air: { danger: (e) => e.level !== 'info', watch: () => true },
};
export const strength = (o: Outlook): Rank => {
  if (o.gusts >= 25 || o.min <= -35 || o.max >= 42 || o.rain >= 50) return 'danger';
  return o.gusts >= 17 || o.min <= -25 || o.max >= 36 || o.rain >= 20 ? 'watch' : 'calm';
};

/** What was found, the worst first, and what is not known. There is no word "safe" here: an empty map does not prove it. */
export function judge(known: Known): { findings: Finding[]; unknown: Danger[] } {
  const findings = DANGERS.flatMap((of): Finding[] => {
    if (of === 'weather') return known.weather ? [{ of, rank: strength(known.weather), n: 0, worst: null }] : [];
    const k = known[of];
    if (!k) return [];
    const events = [...k.events].sort((a, b) => (of === 'quakes' || of === 'air' ? (b.value ?? 0) - (a.value ?? 0) : a.km - b.km));
    const danger = first(events, RULES[of].danger);
    const watch = danger ?? first(events, RULES[of].watch);
    return [{ of, rank: danger ? 'danger' : watch ? 'watch' : 'calm', n: k.n, worst: watch ?? events[0] ?? null }];
  });
  const order: Rank[] = ['danger', 'watch', 'calm'];
  return { findings: findings.sort((a, b) => order.indexOf(a.rank) - order.indexOf(b.rank)), unknown: DANGERS.filter((d) => !known[d]) };
}

// ------------------------------------------------------------------- advice --
export type Thing = 'arctic' | 'winter' | 'coat' | 'jacket' | 'light' | 'heat' | 'umbrella' | 'snowboots' | 'windproof' | 'sun' | 'layers' | 'heights';
/** What to take along, the most important first. */
export function pack(o: Outlook, height: number | null): Thing[] {
  const out: Thing[] = [];
  if (o.min <= -20) out.push('arctic');
  else if (o.min <= -5) out.push('winter');
  else if (o.min <= 7) out.push('coat');
  else if (o.min <= 16) out.push('jacket');
  if (o.max >= 30) out.push('heat');
  else if (o.max >= 20) out.push('light');
  if (o.max - o.min >= 15) out.push('layers');
  if (o.snow >= 1) out.push('snowboots');
  // An umbrella does not live long in such a wind.
  const strong = o.gusts >= 14;
  if (o.rain - o.snow >= 1) out.push(strong ? 'windproof' : 'umbrella');
  else if (strong) out.push('windproof');
  if (o.max >= 18 && o.clouds < 50) out.push('sun');
  if ((height ?? 0) >= 2500) out.push('heights');
  return out;
}

/** The hour of the sun at a longitude; nobody's clock, but it knows morning from night. */
export const sunHour = (at: number, lon: number) => (((at / HOUR + lon / 15) % 24) + 24) % 24;
/** The less the better: a pleasant 20 °C, no wind, nothing falls. */
export function discomfort(h: Hour): number {
  const t = h.temperature ?? 10;
  return (t > 23 ? (t - 23) * 1.5 : Math.max(0, 18 - t)) + (h.rain ?? 0) * 4 + Math.max(0, (h.gusts ?? h.wind ?? 0) - 6) * 1.2;
}
export interface Outing {
  best: Hour;
  hours: Hour[];
  /** All of them are nearly the same. */
  same: boolean;
  /** There is no good time: it is better to stay in. */
  bad: boolean;
}
/** The best hour of a day (0: today) between six in the morning and ten in the evening by the sun; `null`: the forecast has none. */
export function outing(all: readonly Hour[], lon: number, now: number, day: number): Outing | null {
  const today = Math.floor((now / HOUR + lon / 15) / 24);
  const hours = all.filter((h) => {
    const s = sunHour(h.at, lon);
    return h.temperature !== null && Math.floor((h.at / HOUR + lon / 15) / 24) === today + day && s >= 6 && s <= 22 && h.at >= now - HOUR;
  });
  if (!hours.length) return null;
  const by = [...hours].sort((a, b) => discomfort(a) - discomfort(b));
  const best = by[0]!;
  return { best, hours, same: discomfort(by.at(-1)!) - discomfort(best) < 2.5, bad: (best.gusts ?? 0) >= 20 || best.temperature! <= -30 || best.temperature! >= 40 || (best.rain ?? 0) >= 10 };
}
