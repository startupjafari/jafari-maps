/* The order to visit places in. Only numbers go in: the times on the roads from each place to each other one. */

export interface Trip {
  /** Seconds, `[from][to]`; not the same there and back. `null`: there is no way. */
  times: readonly (readonly (number | null)[])[];
  /** Where it begins; `null`: wherever it is best. */
  start: number | null;
  /** Nobody stays at the start: it is only driven off from. */
  idle: boolean;
  /** Back to the start in the end. */
  back: boolean;
  /** At each place, seconds. */
  stay: number;
  /** All the time there is, seconds. */
  most: number;
}
export interface Visits {
  order: number[];
  /** For these there is no time left. */
  left: number[];
  /** No road joins these with the others. */
  cut: number[];
  /** Seconds on the road, with the way back. */
  drive: number;
}

/** So many places besides the start are tried in every order there is (R. Bellman; M. Held, R. Karp, 1962). */
export const EXACT = 12;

/** What `cut` leaves: places with a way to each other. */
function joined({ times, start }: Trip): number[] {
  const all = times.map((_, i) => i);
  const both = (a: number, b: number) => times[a]![b] != null && times[b]![a] != null;
  const near = (a: number) => all.filter((b) => a === b || both(a, b));
  const hub = start ?? all.reduce((best, i) => (near(i).length > near(best).length ? i : best), 0);
  const out: number[] = [];
  for (const i of near(hub).sort((a, b) => (a === hub ? -1 : b === hub ? 1 : near(b).length - near(a).length || a - b))) if (out.every((k) => both(i, k))) out.push(i);
  return out.sort((a, b) => a - b);
}

export function driveOf(times: Trip['times'], order: readonly number[], back: boolean): number {
  let sum = 0;
  for (let i = 1; i < order.length; i++) sum += times[order[i - 1]!]![order[i]!]!;
  return back && order.length > 1 ? sum + times[order.at(-1)!]![order[0]!]! : sum;
}
const lasts = (t: Trip, order: readonly number[]) => driveOf(t.times, order, t.back) + t.stay * (order.length - (t.idle && t.start !== null ? 1 : 0));

/** As many places as there is time for, by the shortest way. */
export function planVisits(asked: Trip): Visits {
  const kept = joined(asked);
  // A way back needs a place to come back to.
  const trip = asked.back && asked.start === null ? { ...asked, start: kept[0] ?? 0 } : asked;
  const cut = trip.times.map((_, i) => i).filter((i) => !kept.includes(i));
  const rest = kept.filter((i) => i !== trip.start);
  const order = rest.length <= EXACT ? exact(trip, rest) : searched(trip, rest);
  return { order, cut, left: kept.filter((i) => !order.includes(i)), drive: driveOf(trip.times, order, trip.back) };
}

export function exact(t: Trip, rest: readonly number[]): number[] {
  const m = rest.length;
  const { start } = t;
  const cost = Float64Array.from({ length: m * m }, (_, i) => t.times[rest[Math.floor(i / m)]!]![rest[i % m]!] ?? Infinity);
  const least = new Float64Array((1 << m) * m).fill(Infinity);
  const from = new Int8Array((1 << m) * m).fill(-1);
  for (let i = 0; i < m; i++) least[(1 << i) * m + i] = start === null ? 0 : t.times[start]![rest[i]!]!;
  const alone = start === null ? 0 : t.idle ? 0 : t.stay;
  let best = { n: 0, drive: Infinity, set: 0, last: -1 };
  for (let set = 1; set < 1 << m; set++) {
    let n = 0;
    for (let s = set; s; s &= s - 1) n++;
    for (let last = 0; last < m; last++) {
      const here = least[set * m + last]!;
      if (here === Infinity) continue;
      const whole = here + (t.back ? t.times[rest[last]!]![start!]! : 0);
      if (whole + n * t.stay + alone <= t.most && (n > best.n || (n === best.n && whole < best.drive))) best = { n, drive: whole, set, last };
      for (let next = 0; next < m; next++) {
        if (set & (1 << next)) continue;
        const k = (set | (1 << next)) * m + next;
        const d = here + cost[last * m + next]!;
        if (d < least[k]!) {
          least[k] = d;
          from[k] = last;
        }
      }
    }
  }
  const order: number[] = [];
  for (let { set, last } = best; last >= 0; ) {
    order.unshift(rest[last]!);
    const before = from[set * m + last]!;
    set &= ~(1 << last);
    last = before;
  }
  return start === null ? order : [start, ...order];
}

/** Insertion where it costs least, then parts of the way are turned round and moved while that helps, from several beginnings. */
export function searched(t: Trip, rest: readonly number[]): number[] {
  const { times, start, back } = t;
  const head = start === null ? 0 : 1;
  const at = (a: number, b: number) => times[a]![b]!;
  const drive = (o: readonly number[]) => driveOf(times, o, back);
  /** What the way between two neighbours costs; past the ends there is none, or the way back. */
  const step = (o: readonly number[], i: number) => (i < o.length - 1 ? at(o[i]!, o[i + 1]!) : back ? at(o.at(-1)!, o[0]!) : 0);
  function put(o: number[], p: number): number {
    let [best, where] = [Infinity, head];
    for (let i = head; i <= o.length; i++) {
      const before = i ? at(o[i - 1]!, p) : 0;
      const after = i < o.length ? at(p, o[i]!) : back ? at(p, o[0]!) : 0;
      const more = before + after - (i ? step(o, i - 1) : 0);
      if (more < best) [best, where] = [more, i];
    }
    o.splice(where, 0, p);
    return best;
  }
  function better(o: number[]): number[] {
    let now = drive(o);
    for (let on = true; on; ) {
      on = false;
      for (let i = head; i < o.length - 1; i++)
        for (let k = i + 1; k < o.length; k++) {
          const turned = [...o.slice(0, i), ...o.slice(i, k + 1).reverse(), ...o.slice(k + 1)];
          const d = drive(turned);
          if (d < now - 1e-6) [o, now, on] = [turned, d, true];
        }
      for (let long = 1; long <= 3; long++)
        for (let i = head; i + long <= o.length; i++) {
          const part = o.slice(i, i + long);
          const others = [...o.slice(0, i), ...o.slice(i + long)];
          for (let k = head; k <= others.length; k++)
            for (const p of long > 1 ? [part, [...part].reverse()] : [part]) {
              const moved = [...others.slice(0, k), ...p, ...others.slice(k)];
              const d = drive(moved);
              if (d < now - 1e-6) [o, now, on] = [moved, d, true];
            }
        }
    }
    return o;
  }
  // The same numbers give the same way: chance is only a sequence here.
  let seed = 7;
  const chance = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  function build(first: number): number[] {
    const o = start === null ? [first] : [start, first];
    const left = rest.filter((p) => p !== first);
    while (left.length) o.length && put(o, left.splice(chance(left.length), 1)[0]!);
    return better(o);
  }
  let best: number[] = [];
  for (let i = 0; i < 6; i++) {
    const o = build(rest[Math.floor((i * rest.length) / 6)]!);
    if (!best.length || drive(o) < drive(best)) best = o;
  }
  for (let i = 0; i < 24; i++) {
    // Four parts of the way in another order: what turning and moving alone cannot do (O. Martin, S. Otto, E. Felten, 1991).
    const cuts = [0, 0, 0].map(() => head + chance(best.length - head + 1)).sort((a, b) => a - b) as [number, number, number];
    const o = better([...best.slice(0, cuts[0]), ...best.slice(cuts[1], cuts[2]), ...best.slice(cuts[0], cuts[1]), ...best.slice(cuts[2])]);
    if (drive(o) < drive(best)) best = o;
  }
  if (lasts(t, best) <= t.most) return best;
  // Too much for the time: what costs the longest way round goes first, and is tried again at the end.
  const dropped: number[] = [];
  while (best.length > head && lasts(t, best) > t.most) {
    const without = best.slice(head).map((p) => best.filter((x) => x !== p));
    const next = without.reduce((a, b) => (drive(b) < drive(a) ? b : a));
    dropped.push(best.find((p) => !next.includes(p))!);
    best = better(next);
  }
  for (const p of [...dropped].reverse()) {
    const o = [...best];
    put(o, p);
    const tried = better(o);
    if (lasts(t, tried) <= t.most) best = tried;
  }
  return best;
}
