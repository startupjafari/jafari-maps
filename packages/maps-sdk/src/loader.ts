import type { MapError } from './types.js';

export type TileKey = string;

export interface TileSink {
  ready(z: number, x: number, y: number, prepared: Uint8Array, blob: Uint8Array): void;
  empty(z: number, x: number, y: number): void;
  broken(z: number, x: number, y: number): void;
  error(e: MapError): void;
}

/** Turns a blob into GPU-ready arrays. */
export interface Preparer {
  prepare(zoom: number, blob: ArrayBuffer, x: number, y: number): Promise<{ prepared: Uint8Array; blob: ArrayBuffer }>;
  close(): void;
}

/** The data itself is damaged: asking for the tile again cannot help. */
export class BadTile extends Error {}

const PARALLEL = 10;
/** Added to the zoom, and to the frame that it carries, of a job of `WorkerPool`: an image file instead of a tile. */
export const PICTURE = 96;

interface Attempt {
  failures: number;
  /** Time before which the tile is not asked for again. */
  after: number;
}

/**
 * Keeps downloads equal to what the engine wants at the moment. The zoom of a tile also carries its kind (see
 * `Map.wanted` in mapengine-wasm); only the URL and the worker need to know.
 */
export class TileLoader {
  private readonly active = new Map<TileKey, AbortController>();
  private readonly retry = new Map<TileKey, Attempt>();
  /** Delivered, but still in `wanted` until the engine looks again. */
  private readonly settled = new Set<TileKey>();
  private wanted: Uint32Array = new Uint32Array();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private closed = false;
  /** The server asked to wait: until then nothing is asked for, not only the refused tile. */
  private quiet = 0;
  /** One report per outage, not one per tile. */
  private failing = false;

  constructor(
    private readonly url: (z: number, x: number, y: number) => string,
    private readonly headers: Record<string, string>,
    private readonly preparer: Preparer,
    private readonly sink: TileSink,
    private readonly request: typeof fetch = (...a) => fetch(...a),
    private readonly clock: () => number = () => performance.now(),
    private readonly parallel = PARALLEL,
  ) {}

  /** `wanted` is z, x, y, … with the most important tile first. */
  update(wanted: Uint32Array): void {
    this.wanted = wanted;
    const keys = new Set<TileKey>();
    for (let i = 0; i < wanted.length; i += 3) keys.add(`${wanted[i]}/${wanted[i + 1]}/${wanted[i + 2]}`);
    for (const [key, abort] of this.active) {
      if (!keys.has(key)) {
        abort.abort();
        this.active.delete(key);
      }
    }
    for (const key of this.settled) if (!keys.has(key)) this.settled.delete(key);
    for (const key of this.retry.keys()) if (!keys.has(key)) this.retry.delete(key);
    this.pump();
  }

  /** The network is back or the user signed in: do not wait any longer. */
  retryNow(): void {
    for (const a of this.retry.values()) a.after = 0;
    this.quiet = 0;
    this.pump();
  }

  close(): void {
    this.closed = true;
    clearTimeout(this.timer);
    for (const a of this.active.values()) a.abort();
    this.active.clear();
    this.preparer.close();
  }

  private pump(): void {
    if (this.closed) return;
    clearTimeout(this.timer);
    const now = this.clock();
    if (this.quiet > now) {
      this.timer = setTimeout(() => this.pump(), Math.max(this.quiet - now, 20));
      return;
    }
    let next = Infinity;
    for (let i = 0; i < this.wanted.length && this.active.size < this.parallel; i += 3) {
      const [z, x, y] = [this.wanted[i]!, this.wanted[i + 1]!, this.wanted[i + 2]!];
      const key = `${z}/${x}/${y}`;
      if (this.active.has(key) || this.settled.has(key)) continue;
      const after = this.retry.get(key)?.after ?? 0;
      if (after > now) next = Math.min(next, after);
      else void this.load(key, z, x, y);
    }
    if (next < Infinity) this.timer = setTimeout(() => this.pump(), Math.max(next - now, 20));
  }

  private async load(key: TileKey, z: number, x: number, y: number): Promise<void> {
    const abort = new AbortController();
    this.active.set(key, abort);
    const current = () => !this.closed && this.active.get(key) === abort;
    try {
      const res = await this.request(this.url(z, x, y), { headers: this.headers, signal: abort.signal });
      if (res.status === 204 || res.status === 404) {
        if (current()) this.done(key, () => this.sink.empty(z, x, y));
        return;
      }
      if (res.status === 429) {
        const wait = Number(res.headers.get('retry-after')) || 1;
        this.quiet = Math.max(this.quiet, this.clock() + Math.min(wait, 60) * 1000);
        // Not a failure of the tile, and nothing to report: it comes a little later.
        if (current()) this.active.delete(key);
        this.pump();
        return;
      }
      if (!res.ok) throw new HttpError(res.status);
      const raw = await res.arrayBuffer();
      const { prepared, blob } = await this.preparer.prepare(z, raw, x, y);
      // A tile that went out of sight meanwhile is still worth keeping.
      if (this.closed) return;
      if (current()) this.active.delete(key);
      this.done(key, () => this.sink.ready(z, x, y, prepared, new Uint8Array(blob)));
    } catch (e) {
      if (!current()) return;
      this.active.delete(key);
      if (e instanceof BadTile) {
        this.done(key, () => this.sink.broken(z, x, y));
        this.sink.error({ code: 'tile', message: `Tile ${title(z, x, y)} is damaged: ${e.message}` });
        return;
      }
      const failures = (this.retry.get(key)?.failures ?? 0) + 1;
      this.retry.set(key, { failures, after: this.clock() + Math.min(1000 * 2 ** (failures - 1), 30_000) });
      if (!this.failing) {
        this.failing = true;
        const denied = e instanceof HttpError && (e.status === 401 || e.status === 403);
        this.sink.error({ code: denied ? 'unauthorized' : 'network', message: `Tile ${title(z, x, y)}: ${(e as Error).message}` });
      }
      this.pump();
    }
  }

  private done(key: TileKey, tell: () => void): void {
    this.active.delete(key);
    this.retry.delete(key);
    this.settled.add(key);
    this.failing = false;
    tell();
    this.pump();
  }
}

function title(z: number, x: number, y: number): string {
  return `${['', 'north ', 'south '][z >> 7] ?? ''}${['', 'terrain ', 'contours '][(z >> 5) & 3] ?? ''}${z & 31}/${x}/${y}`;
}

class HttpError extends Error {
  constructor(readonly status: number) {
    super(`HTTP ${status}`);
  }
}

interface Reply {
  id: number;
  prepared?: Uint8Array;
  blob?: ArrayBuffer;
  error?: string;
  fatal?: string;
}

/** Web workers that prepare tiles. */
export class WorkerPool implements Preparer {
  private readonly workers: { worker: Worker; busy: number }[] = [];
  private readonly jobs = new Map<number, { ok(r: { prepared: Uint8Array; blob: ArrayBuffer }): void; fail(e: Error): void }>();
  private next = 0;

  /** `terrainZooms` are the deepest ones with heights in the frames, `radius` that of another body than the Earth. */
  constructor(private readonly terrainZooms: readonly number[] = [], private readonly radius = 0, count = Math.min(Math.max((navigator.hardwareConcurrency || 2) - 1, 1), 3)) {
    for (let i = 0; i < count; i++) {
      const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
      const entry = { worker, busy: 0 };
      worker.onmessage = ({ data }: MessageEvent<Reply>) => {
        entry.busy--;
        const job = this.jobs.get(data.id);
        this.jobs.delete(data.id);
        if (data.prepared && data.blob) job?.ok({ prepared: data.prepared, blob: data.blob });
        else if (data.fatal) job?.fail(new Error(data.fatal));
        else job?.fail(new BadTile(data.error ?? 'unknown error'));
      };
      worker.onerror = (e) => {
        // The script did not load: fail what is waiting, tiles will retry.
        entry.busy = 0;
        for (const job of this.jobs.values()) job.fail(new Error(e.message || 'the tile worker failed'));
        this.jobs.clear();
      };
      this.workers.push(entry);
    }
  }

  prepare(zoom: number, blob: ArrayBuffer, x: number, y: number): Promise<{ prepared: Uint8Array; blob: ArrayBuffer }> {
    const entry = this.workers.reduce((a, b) => (b.busy < a.busy ? b : a));
    entry.busy++;
    const id = this.next++;
    return new Promise((ok, fail) => {
      this.jobs.set(id, { ok, fail });
      entry.worker.postMessage({ id, zoom, x, y, source: Math.min(zoom & 31, this.terrainZooms[zoom >> 7] ?? 0), radius: this.radius, blob }, [blob]);
    });
  }

  close(): void {
    for (const w of this.workers) w.worker.terminate();
    this.jobs.clear();
  }
}
