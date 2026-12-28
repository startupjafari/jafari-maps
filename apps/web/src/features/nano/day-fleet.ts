/* A day of several vehicles: which goes where and when, with the hours when a place takes goods and how much a vehicle holds. Only numbers go in. */

export interface Stop {
  /** Seconds from the start of the day when it may be begun, and the last moment to begin. */
  open: number;
  close: number;
  load: number;
}
export interface Fleet {
  /** Seconds, `[from][to]`; 0 is the start of all vehicles, `stops[i]` is the place `i + 1`. `null`: there is no way. */
  times: readonly (readonly (number | null)[])[];
  stops: readonly Stop[];
  vehicles: number;
  /** Of each vehicle; `null`: anything fits. */
  capacity: number | null;
  /** At each place, seconds. */
  stay: number;
  /** All have to be done by then, seconds from the start. */
  most: number;
  back: boolean;
}
export interface Tour {
  /** Places by their numbers in `times`. */
  order: number[];
  /** When each is reached and begun, seconds from the start. */
  arrive: number[];
  begin: number[];
  end: number;
  drive: number;
  load: number;
}
export interface Plan {
  tours: Tour[];
  /** No vehicle can do these in its hours or its load. */
  left: number[];
}

/** One vehicle through its places in this order; `null`: it cannot be. */
export function run(f: Fleet, order: readonly number[]): Tour | null {
  const t: Tour = { order: [...order], arrive: [], begin: [], end: 0, drive: 0, load: 0 };
  let [at, now] = [0, 0];
  for (const p of order) {
    const way = f.times[at]![p];
    const s = f.stops[p - 1]!;
    if (way == null) return null;
    now += way;
    t.drive += way;
    t.arrive.push(now);
    now = Math.max(now, s.open);
    if (now > s.close) return null;
    t.begin.push(now);
    now += f.stay;
    t.load += s.load;
    at = p;
  }
  if (f.capacity !== null && t.load > f.capacity) return null;
  if (order.length && f.back) {
    const way = f.times[at]![0];
    if (way == null) return null;
    now += way;
    t.drive += way;
  }
  t.end = now;
  return now <= f.most ? t : null;
}
/** Less is better: the way of all, and a little of the longest day, so that one does not do everything while another stands. */
const cost = (tours: readonly Tour[]) => tours.reduce((s, t) => s + t.drive, 0) + 0.3 * Math.max(0, ...tours.map((t) => t.end));

export function planFleet(f: Fleet): Plan {
  const all = f.stops.map((_, i) => i + 1);
  const empty = (): Tour[] => Array.from({ length: f.vehicles }, () => run(f, [])!);
  /** Puts a place where it costs least; `false`: nowhere. */
  const put = (tours: Tour[], p: number): boolean => {
    let best: { v: number; t: Tour; c: number } | null = null;
    for (const [v, old] of tours.entries())
      for (let i = 0; i <= old.order.length; i++) {
        const t = run(f, old.order.toSpliced(i, 0, p));
        if (!t) continue;
        const c = cost(tours.with(v, t));
        if (!best || c < best.c - 1e-9) best = { v, t, c };
        // Vehicles with nothing to do are all alike.
        if (!old.order.length) break;
      }
    if (best) tours[best.v] = best.t;
    return !!best;
  };
  const better = (tours: Tour[]) => {
    for (let on = true, n = 0; on && n < 200; n++) {
      on = false;
      const now = cost(tours);
      let best: { c: number; a: number; b: number; ta: Tour; tb: Tour } | null = null;
      const offer = (a: number, b: number, ta: Tour | null, tb: Tour | null) => {
        if (!ta || !tb) return;
        const c = cost(tours.map((t, i) => (i === a ? ta : i === b ? tb : t)));
        if (c < (best?.c ?? now) - 1e-6) best = { c, a, b, ta, tb };
      };
      for (const [a, x] of tours.entries())
        for (let i = 0; i < x.order.length; i++) {
          const without = x.order.toSpliced(i, 1);
          const less = run(f, without);
          if (!less) continue;
          for (const [b, y] of tours.entries()) {
            if (a === b) {
              for (let k = 0; k <= without.length; k++) offer(a, a, run(f, without.toSpliced(k, 0, x.order[i]!)), less);
              for (let k = i + 1; k < x.order.length; k++) offer(a, a, run(f, [...x.order.slice(0, i), ...x.order.slice(i, k + 1).reverse(), ...x.order.slice(k + 1)]), less);
              continue;
            }
            for (let k = 0; k <= y.order.length; k++) offer(a, b, less, run(f, y.order.toSpliced(k, 0, x.order[i]!)));
            // The ends of two days change places.
            if (a < b) for (let k = 0; k <= y.order.length; k++) offer(a, b, run(f, [...x.order.slice(0, i), ...y.order.slice(k)]), run(f, [...y.order.slice(0, k), ...x.order.slice(i)]));
          }
        }
      if (best) {
        const { a, b, ta, tb } = best as { a: number; b: number; ta: Tour; tb: Tour };
        tours[a] = ta;
        if (a !== b) tours[b] = tb;
        on = true;
      }
    }
  };
  const possible = all.filter((p) => run(f, [p]));
  const far = (p: number) => f.times[0]![p] ?? 0;
  // The strictest first, the farthest first, and the heaviest first: what is best is not known before.
  const orders = [
    possible.toSorted((a, b) => f.stops[a - 1]!.close - f.stops[b - 1]!.close || far(b) - far(a)),
    possible.toSorted((a, b) => far(b) - far(a)),
    possible.toSorted((a, b) => f.stops[b - 1]!.load - f.stops[a - 1]!.load || far(b) - far(a)),
  ];
  let best: { tours: Tour[]; left: number[] } | null = null;
  for (const order of orders) {
    const tours = empty();
    let left = order.filter((p) => !put(tours, p));
    better(tours);
    // A better order makes room for some that did not fit.
    left = left.filter((p) => !put(tours, p));
    if (!best || left.length < best.left.length || (left.length === best.left.length && cost(tours) < cost(best.tours))) best = { tours, left };
  }
  return { tours: best!.tours.filter((t) => t.order.length), left: [...best!.left, ...all.filter((p) => !possible.includes(p))].sort((a, b) => a - b) };
}
