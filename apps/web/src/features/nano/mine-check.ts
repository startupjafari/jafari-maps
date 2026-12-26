import type { Language, LngLat } from '@jafari/maps';
import type { Happening } from '../command/model';
import { inside } from './answers';
import { ahead, type Danger, type Event, type Outlook, outlook, type Rank, RULES, strength } from './judge';
import { AROUND, eventsAround, type Hazard, type Hit, HAZARDS, inStorms, type Known, type Storm, stormsNow, whatIsKnown } from './mine-events';
import { byOwner, near } from './mine-geo';
import { type Weather, weatherOf } from './mine-weather';

const HOUR = 3_600_000;
export const DAY = 24 * HOUR;

/** Places of the user as points; a line or an area has several. `of`: whose each point is. */
export interface Spots {
  points: readonly LngLat[];
  of: readonly number[];
  /** What happens inside of an area is at no distance from it. */
  areas?: readonly { object: number; rings: LngLat[][] }[];
}

export interface Look {
  /** Without it, the usual distance of each hazard. */
  km: number | null;
  days: number | null;
  magnitude: number | null;
  zone: boolean;
  /** Another usual time for some hazards. */
  back?: Partial<Record<Hazard, number>>;
}
export const kmOf = (h: Hazard, l: Pick<Look, 'km'>) => l.km ?? AROUND[h].km;
export const daysOf = (h: Hazard, l: Pick<Look, 'days' | 'back'>) => l.days ?? l.back?.[h] ?? AROUND[h].days;

/** The same object by the point that is nearest or lies deepest in a storm. */
function best(list: readonly Hit[], of: readonly number[]): Hit[] {
  const rank = (h: Hit) => (h.zone === 'wind' ? 0 : h.zone === 'cone' ? 1 : 2);
  const out = new Map<number, Hit>();
  for (const h of list) {
    const object = of[h.object]!;
    const old = out.get(object);
    if (!old || rank(h) < rank(old) || (rank(h) === rank(old) && h.km < old.km)) out.set(object, { ...h, object });
  }
  return [...out.values()];
}
function hitsIn(s: Spots, events: readonly Happening[], km: number): Hit[] {
  const hits = byOwner(near(s.points, events.map((e) => e.position), km), s.of).map((h): Hit => ({ object: h.object, km: h.km, n: h.n, event: events[h.event]! }));
  for (const a of s.areas ?? []) {
    const within = events.filter((e) => inside(e.position, [a.rings]));
    if (!within.length) continue;
    const old = hits.find((h) => h.object === a.object);
    const hit = { object: a.object, km: 0, n: Math.max(old?.n ?? 0, within.length), event: within[0]! };
    if (old) Object.assign(old, hit);
    else hits.push(hit);
  }
  return hits;
}

export interface Checked {
  hits: ReadonlyMap<Hazard, Hit[]>;
  events: ReadonlyMap<Hazard, Happening[]>;
  storms: Storm[];
  known: Known;
  whole: boolean;
}
/** What happens near the objects, hazard by hazard. A hazard without data is not in `hits`. */
export async function check(s: Spots, hazards: readonly Hazard[], look: Look, lang: Language, signal: AbortSignal): Promise<Checked> {
  const known = await whatIsKnown(hazards, signal);
  const hits = new Map<Hazard, Hit[]>();
  const events = new Map<Hazard, Happening[]>();
  let storms: Storm[] = [];
  let whole = true;
  await Promise.all(
    known.known.map(async (h) => {
      const since = Date.now() - daysOf(h, look) * DAY;
      if (h === 'storms') {
        storms = await stormsNow(signal, lang, since);
        events.set(h, storms.map((x) => x.event));
        return void hits.set(h, best(inStorms(s.points, storms, kmOf(h, look), look.zone), s.of));
      }
      const got = await eventsAround(s.points, kmOf(h, look), AROUND[h].kind, since, signal);
      whole &&= got.whole;
      const list = h === 'quakes' && look.magnitude !== null ? got.events.filter((e) => (e.value ?? 0) >= look.magnitude!) : got.events;
      events.set(h, list);
      hits.set(h, hitsIn(s, list, kmOf(h, look)));
    }),
  );
  return { hits, events, storms, known, whole };
}

export interface Threat {
  object: number;
  of: Danger;
  rank: Exclude<Rank, 'calm'>;
  hit: Hit | null;
  weather: Outlook | null;
}
/** Nearer than this it is a danger, km: the distances of the rules in judge.ts. */
const DANGER: Record<Hazard, number> = { quakes: 300, fires: 20, volcanoes: 100, storms: 500, air: 25 };
const asEvent = (e: Happening): Event => ({ at: e.position, value: e.value, level: e.level, km: 0, name: '' });

export interface Threats {
  list: Threat[];
  checked: Checked;
  weather: Weather | null;
  outlooks: (Outlook | null)[];
}
/** The rules of the question "is it dangerous there" for many objects at once. `hours`: how far ahead the weather counts. */
export async function threats(s: Spots, lang: Language, signal: AbortSignal, o: { hours: number; back?: Look['back'] } = { hours: 72 }): Promise<Threats> {
  const look: Look = { km: null, days: null, magnitude: null, zone: false, back: o.back };
  const first = firsts(s);
  const now = Date.now();
  const [checked, weather] = await Promise.all([check(s, HAZARDS, look, lang, signal), weatherOf(first, now - 3 * HOUR, now + o.hours * HOUR, ['temperature', 'gusts', 'precipitation'], signal)]);
  const list: Threat[] = [];
  for (const h of checked.known.known) {
    const events = checked.events.get(h)!;
    const zone = (x: Hit) => h === 'storms' && x.zone !== undefined;
    const danger = h === 'storms' ? checked.hits.get(h)!.filter((x) => zone(x) || x.km <= DANGER.storms) : hitsIn(s, events.filter((e) => RULES[h].danger(asEvent(e))), DANGER[h]);
    const seen = new Set(danger.map((x) => x.object));
    const watch = h === 'storms' ? checked.hits.get(h)! : hitsIn(s, events.filter((e) => RULES[h].watch(asEvent(e))), AROUND[h].km);
    for (const hit of danger) list.push({ object: hit.object, of: h, rank: 'danger', hit, weather: null });
    for (const hit of watch) if (!seen.has(hit.object)) list.push({ object: hit.object, of: h, rank: 'watch', hit, weather: null });
  }
  // Neighbours share the hours, so they share what is concluded of them.
  const made = new Map<unknown, Outlook | null>();
  const outlooks = first.map((_, i) => {
    const hours = weather?.hours[i];
    if (!hours) return null;
    if (!made.has(hours)) made.set(hours, outlook(ahead(hours, now, o.hours)));
    return made.get(hours)!;
  });
  outlooks.forEach((w, object) => {
    const rank = w ? strength(w) : 'calm';
    if (rank !== 'calm') list.push({ object, of: 'weather', rank, hit: null, weather: w });
  });
  return { list, checked, weather, outlooks };
}
/** One point for each object. */
export function firsts(s: Spots): LngLat[] {
  const out: LngLat[] = [];
  s.of.forEach((o, i) => (out[o] ??= s.points[i]!));
  return out;
}
