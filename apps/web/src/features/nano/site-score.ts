import type { LngLat } from '@jafari/maps';
import { haversine } from '../../lib/geo';

/* The mark of a place. Three parts, each from 0 to 1, and weights that are shown to the person; nothing else goes in. */

/** The answer of /analytics/sites. */
export interface Sites {
  resolution: number;
  radius: number;
  cells: string[];
  centres: LngLat[];
  /** In the cell itself. */
  own: number[];
  /** Within the radius of each cell. */
  people: number[];
  counts: Record<string, number[]>;
  /** To the nearest rival, metres; `null`: farther than the radius. */
  nearest: (number | null)[];
  /** In the whole window. */
  totals: Record<string, number>;
  population: number;
  estimated: boolean;
  sources: string[];
}
export interface Marks {
  /** 0 to 100 for every cell; `null`: too few people live there to advise it. */
  score: (number | null)[];
  /** People for each such place when the new one is open. */
  each: number[];
}

/** So good are nine of ten: one strange cell must not make all the others look bad. */
function high(list: readonly number[]): number {
  const up = [...list].sort((a, b) => a - b);
  return up[Math.floor(0.9 * (up.length - 1))] ?? 0;
}
const part = (v: number, most: number) => (most > 0 ? Math.min(1, v / most) : 0);

/** The least of people near, as a share of what the busiest tenth of the town has: below it is a factory, a park or an edge of the town. */
const LIVED = 0.25;

export function markAll(s: Sites, weights: readonly [number, number, number], draws: readonly string[]): Marks {
  const each = s.people.map((p, i) => p / ((s.counts.rivals?.[i] ?? 0) + 1));
  const busy = s.people.filter((p) => p > 0);
  const least = Math.max(100, high(busy) * LIVED);
  const good = s.people.map((p) => p >= least);
  const top = (list: readonly number[]) => high(list.filter((_, i) => good[i]));
  const [people, room] = [top(s.people), top(each)];
  const by = draws.map((d) => [s.counts[d] ?? [], top(s.counts[d] ?? [])] as const).filter(([, most]) => most > 0);
  // Where the map knows nothing that brings people by, the other two share its weight.
  const [a, b, c] = by.length ? weights : [(weights[0] * 100) / (weights[0] + weights[1]), (weights[1] * 100) / (weights[0] + weights[1]), 0];
  const score = s.people.map((p, i) => {
    if (!good[i]) return null;
    const near = by.length ? by.reduce((sum, [list, most]) => sum + part(list[i] ?? 0, most), 0) / by.length : 0;
    return a * part(p, people) + b * part(each[i]!, room) + c * near;
  });
  return { score, each };
}

/** Km² of a cell of the ninth size; one size up is seven times more. */
const CELL = 0.105;
/** Is it lived in here too, and not only around: a yard of a factory between houses is not a place to advise. */
function amongHomes(s: Sites, i: number): boolean {
  const usual = (s.people[i]! * CELL * 7 ** (9 - s.resolution)) / (Math.PI * (s.radius / 1000) ** 2);
  return s.own[i]! >= 0.5 * usual;
}

/** The best ones that are not the same place: farther from each other than people go. */
export function choose(s: Sites, m: Marks, most: number): number[] {
  const apart = Math.max(1000, s.radius * 1.5);
  const order = m.score.map((v, i) => [v ?? -1, i] as const).filter(([v]) => v > 0).sort((a, b) => b[0] - a[0]);
  const out: number[] = [];
  const least = (order[0]?.[0] ?? 0) * 0.6;
  for (const [v, i] of order) {
    if (out.length === most || v < least) break;
    if (amongHomes(s, i) && out.every((k) => haversine(s.centres[k]!, s.centres[i]!) > apart)) out.push(i);
  }
  return out;
}

export interface Others {
  name: string;
  objects: number;
  people: number;
}
/** How the map knows such places here beside other towns; `null`: nothing to compare with. `times`: so many times fewer than usual. */
export function coverage(here: Omit<Others, 'name'>, others: readonly Others[]): { times: number; mine: number; usual: number } | null {
  const rate = (o: Omit<Others, 'name'>) => (o.objects / o.people) * 10_000;
  const known = others.filter((o) => o.people > 20_000).map(rate).sort((a, b) => a - b);
  if (!known.length || here.people <= 0) return null;
  const usual = known.length % 2 ? known[known.length >> 1]! : (known[known.length / 2 - 1]! + known[known.length / 2]!) / 2;
  const mine = rate(here);
  return { times: mine > 0 ? usual / mine : usual > 0 ? Infinity : 1, mine, usual };
}
/** From here on the map is not complete rather than the town short of something. */
export const POOR = 2.5;
