import { moment } from './atmosphere.js';
import { finite, full } from './checks.js';
import type { Engine } from './engine.js';
import type { Neighbour, NeighbourSpot, Padding, WorldId } from './types.js';

export const WORLDS: readonly WorldId[] = ['earth', 'moon'];

/** Width of the pictures of `scripts/worlds.mjs`. */
const SIDE = 1536;
/** A finger covers so much around the middle of what it presses, CSS pixels. */
const FINGER = 22;

/** Literal paths, so that bundlers find the files. */
const FILES: Readonly<Record<WorldId, () => URL>> = {
  earth: () => new URL('./worlds/earth.jpg', import.meta.url),
  moon: () => new URL('./worlds/moon.jpg', import.meta.url),
};

interface Known {
  id: WorldId;
  /** ms since 1970. */
  time: number;
  padding: Required<Padding>;
}

export function checkNeighbour(n: Neighbour, own: WorldId | null): Known {
  if (!WORLDS.includes(n.id)) throw new TypeError(`Unknown world: ${String(n.id)}`);
  if (n.id === own) throw new TypeError('The neighbour is another world than that of the map');
  const p = full(n.padding);
  finite(p.top, p.right, p.bottom, p.left);
  const at: Date = typeof n.time === 'number' ? new Date(n.time) : (n.time ?? new Date());
  return { id: n.id, time: moment(at), padding: p };
}

/** Which one a pointer means. `globe`: middle and radius of the globe of the map, which lies before the ball. */
export function hit(s: NeighbourSpot | null, at: readonly [number, number], touch: boolean, globe: ArrayLike<number>): boolean {
  if (!s || Math.hypot(at[0] - s.x, at[1] - s.y) > Math.max(s.radius + (touch ? 8 : 3), FINGER)) return false;
  return s.toScale || globe.length < 3 || Math.hypot(at[0] - globe[0]!, at[1] - globe[1]!) > globe[2]!;
}

/** The engine tells five numbers or none. */
export function spotOf(v: ArrayLike<number>): NeighbourSpot | null {
  if (v.length < 5) return null;
  return { id: WORLDS[v[4]!]!, x: v[0]!, y: v[1]!, radius: v[2]!, toScale: v[3] === 1 };
}

const same = (a: NeighbourSpot | null, b: NeighbourSpot | null) =>
  a === b || (!!a && !!b && a.id === b.id && a.toScale === b.toScale && Math.max(Math.abs(a.x - b.x), Math.abs(a.y - b.y), Math.abs(a.radius - b.radius)) < 0.25);

interface Host {
  /** `null` while there is none to talk to. */
  engine(): Engine | null;
  wake(): void;
  /** Pixels of an image file, made away from the main thread. */
  decode(file: ArrayBuffer): Promise<Uint8Array>;
  changed(s: NeighbourSpot | null): void;
}

/** The other world beside the globe. Kept for a new engine; its picture is loaded when it is first asked for. */
export class Company {
  private now: Known | null = null;
  private picture: { id: WorldId; rgba: Uint8Array } | null = null;
  private loading: WorldId | null = null;
  /** Who has the picture already: it is large. */
  private given: { engine: Engine; id: WorldId } | null = null;
  /** Who has the picture of the world of its own map. */
  private lent: Engine | null = null;
  private spot: NeighbourSpot | null = null;
  private closed = false;

  constructor(private readonly own: WorldId | null, private readonly host: Host) {}

  get(): Known | null {
    return this.now;
  }

  set(n: Neighbour | null): void {
    this.now = n && checkNeighbour(n, this.own);
    const e = this.host.engine();
    if (e) this.push(e);
    this.host.wake();
  }

  push(e: Engine): void {
    const n = this.now;
    if (this.given?.id !== n?.id) this.given = null;
    if (!n) return e.set_neighbour('', 0, 0, 0, 0, 0);
    const p = n.padding;
    e.set_neighbour(n.id, n.time / 1000, p.top, p.right, p.bottom, p.left);
    if (this.picture?.id !== n.id) return void this.load(n.id);
    if (this.given?.engine !== e) this.give(e, this.picture);
  }

  private give(e: Engine, p: { id: WorldId; rgba: Uint8Array }): void {
    if (!e.set_neighbour_picture(SIDE, p.rgba)) throw new Error('not the picture of a world');
    this.given = { engine: e, id: p.id };
  }

  private async load(id: WorldId): Promise<void> {
    if (this.loading === id) return;
    this.loading = id;
    try {
      const rgba = await this.fetch(id);
      if (this.closed) return;
      this.picture = { id, rgba };
      const e = this.host.engine();
      if (!e || this.now?.id !== id) return;
      this.give(e, this.picture);
      this.host.wake();
    } catch (err) {
      // The map works without it; the next call tries again.
      if (!this.closed) console.error(`The picture of the ${id} did not load`, err);
    } finally {
      if (this.loading === id) this.loading = null;
    }
  }

  /** The way to the other world begins: this one will become a ball. */
  async leave(): Promise<void> {
    const e = this.host.engine();
    if (!this.own || !e || this.lent === e) return;
    try {
      const rgba = await this.fetch(this.own);
      if (this.closed || this.host.engine() !== e || !e.set_own_picture(SIDE, rgba)) return;
      this.lent = e;
      this.host.wake();
    } catch {
      // The globe stays as it is; the other map shows the ball.
    }
  }

  private async fetch(id: WorldId): Promise<Uint8Array> {
    const res = await fetch(FILES[id]());
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return this.host.decode(await res.arrayBuffer());
  }

  at(): NeighbourSpot | null {
    return this.spot && { ...this.spot };
  }

  /** After every frame. */
  look(e: Engine): void {
    const s = spotOf(e.neighbour());
    if (same(s, this.spot)) return;
    this.spot = s;
    this.host.changed(this.at());
  }

  hit(at: readonly [number, number], touch: boolean): WorldId | null {
    const e = this.host.engine();
    return this.spot && e && hit(this.spot, at, touch, e.globe()) ? this.spot.id : null;
  }

  close(): void {
    this.closed = true;
  }
}
