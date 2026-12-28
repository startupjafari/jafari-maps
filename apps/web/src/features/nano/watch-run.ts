import type { Language, LngLat } from '@jafari/maps';
import { watchDict } from '../../i18n/nano-watch';
import { session } from '../../lib/session';
import { getAlerts, type Happening } from '../command/model';
import { AROUND, calmly, eventsAround, type Hazard, HAZARDS, type Known, whatIsKnown } from './mine-events';
import { near } from './mine-geo';
import { saved } from './mine-objects';
import { eventWords, farOf } from './mine-words';
import { type News, watch, type Watching } from './watch-store';

/* One look a minute at what is watched. The first look at a watch is silent: what is there already is not new. */

const DAY = 86_400_000;
/** How far back a look goes: an event may be told about later than it was. */
const BACK: Record<Hazard, number> = { quakes: 1, fires: 1, volcanoes: 7, storms: 7, air: 1 };
/** A hot spot this near to one that is known is the same fire, or the same plant seen by the next satellite, km. */
const SAME_FIRE = 3;

/** From what strength on it is told of. */
export const matters = (h: Hazard, e: Happening, magnitude: number | null) => (h === 'quakes' ? (e.value ?? 0) >= (magnitude ?? 4.5) : h === 'air' ? e.level !== 'info' : true);
const names = (e: Happening) => [e.id, ...e.also.map((a) => `${a.source}/${a.object}`)];

interface Seen {
  ids: Set<string>;
  at: LngLat[];
}
export interface Fresh {
  event: Happening;
  km: number;
  who: number;
}
/** What of the events near the points was not there before; remembers all of them. `null` of `seen`: everything is old. */
export function newOf(h: Hazard, events: readonly Happening[], points: readonly LngLat[], km: number, magnitude: number | null, seen: Seen | null): { fresh: Fresh[]; seen: Seen } {
  const list = events.filter((e) => matters(h, e, magnitude));
  const hits = near(list.map((e) => e.position), points, km).map((x) => ({ event: list[x.object]!, km: x.km, who: x.event }));
  const now: Seen = { ids: new Set([...(seen?.ids ?? []), ...hits.flatMap((x) => names(x.event))]), at: [...(seen?.at ?? []), ...(h === 'fires' ? hits.map((x) => x.event.position) : [])].slice(-5000) };
  if (!seen) return { fresh: [], seen: now };
  let fresh = hits.filter((x) => !names(x.event).some((n) => seen.ids.has(n)));
  if (h === 'fires' && fresh.length && seen.at.length) {
    const old = new Set(near(fresh.map((x) => x.event.position), seen.at, SAME_FIRE).map((x) => x.object));
    fresh = fresh.filter((_, i) => !old.has(i));
  }
  return { fresh: fresh.sort((a, b) => a.km - b.km), seen: now };
}

const seen = new Map<string, Seen>();
const versions = new Map<string, string>();
let alerts: Set<string> | null = null;

const versionOf = (k: Known, h: Hazard) => k.sources.filter((s) => s.kind === AROUND[h].kind).map((s) => `${s.id} ${s.fetched} ${s.observed}`).sort().join();

/** Everything new since the last look, one line for each watch and hazard. Throws when the server does not answer. */
export async function lookAround(lang: Language, signal: AbortSignal): Promise<News[]> {
  const list = watch.get().list;
  const d = watchDict[lang];
  const out: News[] = [];
  const add = (h: Hazard, w: Watching, fresh: readonly Fresh[]) => {
    const [first] = fresh;
    if (first) out.push({ id: `${w.id} ${first.event.id}`, hazard: h, title: [d.one[h], h !== 'fires' && eventWords(h, first.event, lang), fresh.length > 1 && d.more(fresh.length - 1)].filter(Boolean).join(', '), text: d.from(farOf(lang, first.km), w.names[first.who]!), at: first.event.position });
  };

  const here = list.filter((w) => !w.rules.length);
  if (here.length) {
    const known = await whatIsKnown(HAZARDS.filter((h) => here.some((w) => w.hazards.includes(h))), signal);
    for (const w of here)
      for (const h of w.hazards) {
        const key = `${w.id} ${h}`;
        // Without data nothing is learnt: the first look is still ahead.
        if (!known.known.includes(h) || versions.get(key) === versionOf(known, h)) continue;
        const km = w.km ?? AROUND[h].km;
        const { events } = await eventsAround(w.points, km, AROUND[h].kind, Date.now() - BACK[h] * DAY, signal);
        const r = newOf(h, events, w.points, km, w.magnitude, seen.get(key) ?? null);
        seen.set(key, r.seen);
        versions.set(key, versionOf(known, h));
        add(h, w, r.fresh);
      }
  }

  const there = list.filter((w) => w.rules.length);
  if (there.length && session.get().user) {
    const { alerts: open } = await calmly(() => getAlerts('open', 200, signal), signal);
    const old = alerts;
    alerts = new Set([...(old ?? []), ...open.map((a) => a.alert)]);
    if (old)
      for (const w of there)
        for (const h of w.hazards) {
          const mine = open.filter((a) => !old.has(a.alert) && w.rules.includes(a.rule) && a.kind === AROUND[h].kind);
          if (!mine.length) continue;
          // The places stand in the layer on the server, not here.
          const o = w.layer ? await saved('layers', [w.layer]) : null;
          const at = near(mine.map((a) => a.position), o?.points ?? w.points, 21_000).map((x): Fresh => ({ event: mine[x.object]!, km: x.km, who: o ? o.of[x.event]! : x.event }));
          add(h, o ? { ...w, names: o.list.map((m) => m.name) } : w, at.sort((a, b) => a.km - b.km));
        }
  }
  return out;
}
export const forgetSeen = () => (seen.clear(), versions.clear(), (alerts = null));
