import { PICTURE, type Preparer, TileLoader, BadTile } from './loader.js';
import type { ImageOverlay, MapError } from './types.js';

export interface FlatPicture {
  /** Full address of a tile. */
  url(z: number, x: number, y: number): string;
  bounds: Float64Array;
  minZoom: number;
  maxZoom: number;
  opacity: number;
  order: number;
  night: boolean;
  /** Red, green, blue and opacity of both, 0..1; or empty. */
  poles: Float32Array;
  /** Of the divider: 0 both, 1 left, 2 right. */
  side: 0 | 1 | 2;
  /** West, south, east, north and the last zoom; or empty. */
  detail: Float64Array;
  /** The zooms of nothing and of all; or empty. */
  fade: Float64Array;
}

/** Fewer than for the map itself, which matters more. */
const PARALLEL = 6;
/** Pictures of the last version stay at most this long, ms. */
const LATE = 2000;

const COLOR = /^#[0-9a-f]{8}$/i;
function polesOf(poles: ImageOverlay['poles']): Float32Array {
  if (!poles) return new Float32Array();
  if (poles.length !== 2 || !poles.every((c) => COLOR.test(c))) throw new TypeError('poles are two colours, #rrggbbaa');
  return Float32Array.from(poles.flatMap((c) => [1, 3, 5, 7].map((i) => parseInt(c.slice(i, i + 2), 16) / 255)));
}

/** Checks an image overlay. The API key goes with every request, so only the own server is asked. */
export function checkPicture(o: ImageOverlay, baseUrl: string, page = globalThis.location?.href): FlatPicture {
  if (typeof o.url !== 'function') throw new TypeError('url is a function of z, x and y');
  const whole = (name: string, v: number) => {
    if (!Number.isInteger(v) || v < 0 || v > 22) throw new TypeError(`${name} must be a whole number from 0 to 22`);
    return v;
  };
  const [minZoom, maxZoom] = [whole('minZoom', o.minZoom), whole('maxZoom', o.maxZoom)];
  if (minZoom > maxZoom) throw new TypeError('minZoom is larger than maxZoom');
  const box = (b: ImageOverlay['bounds']) => {
    const [w, s, e, n] = b;
    if (!b.every(Number.isFinite) || !(w < e && s < n)) throw new TypeError('bounds are west, south, east, north');
    return b;
  };
  box(o.bounds);
  const detail = o.detail ? [...box(o.detail.bounds), whole('maxZoom', o.detail.maxZoom)] : [];
  const fade = o.fade ?? [];
  if (o.fade && (fade.length !== 2 || !fade.every(Number.isFinite))) throw new TypeError('fade is two zooms');
  const opacity = o.opacity ?? 1;
  if (!Number.isFinite(opacity)) throw new TypeError('An opacity is a number from 0 to 1');
  const light = o.light ?? 'always';
  if (light !== 'always' && light !== 'night') throw new TypeError(`Unknown light: ${String(light)}`);
  const side = (['both', 'left', 'right'] as const).indexOf(o.side ?? 'both') as 0 | 1 | 2 | -1;
  if (side < 0) throw new TypeError(`Unknown side: ${String(o.side)}`);
  const home = new URL(`${baseUrl.replace(/\/+$/, '')}/`, page);
  const url = (z: number, x: number, y: number) => {
    const full = new URL(o.url(z, x, y), home);
    if (full.origin !== home.origin) throw new TypeError(`Pictures come only from ${home.origin}`);
    return full.href;
  };
  url(minZoom, 0, 0);
  return { url, bounds: Float64Array.from(o.bounds), minZoom, maxZoom, opacity: Math.min(Math.max(opacity, 0), 1), order: Math.round(o.order ?? 0), night: light === 'night', poles: polesOf(o.poles), side: side as 0 | 1 | 2, detail: Float64Array.from(detail), fade: Float64Array.from(fade) };
}

/** The same addresses: nothing has to be loaded again. */
export function sameTiles(a: FlatPicture, b: FlatPicture): boolean {
  const [z, last] = [a.minZoom, 2 ** a.minZoom - 1];
  return (
    a.minZoom === b.minZoom && a.maxZoom === b.maxZoom && a.bounds.every((v, i) => v === b.bounds[i]) &&
    a.detail.length === b.detail.length && a.detail.every((v, i) => v === b.detail[i]) &&
    a.url(z, 0, 0) === b.url(z, 0, 0) && a.url(z, last, last) === b.url(z, last, last)
  );
}

export interface PictureSink {
  /** Empty: nothing here. */
  tile(z: number, x: number, y: number, rgba: Uint8Array): void;
  error(e: MapError): void;
  /** Time to drop the pictures of the last version, if there was one. */
  late: (() => void) | null;
}

/** Loads the tiles of one image overlay. A new version of it gets a new loader, so late answers cannot mix. */
export class PictureLoader {
  private readonly loader: TileLoader;
  private readonly timer: ReturnType<typeof setTimeout> | undefined;

  constructor(p: Pick<FlatPicture, 'url'>, headers: Record<string, string>, pool: Preparer, sink: PictureSink, request?: typeof fetch) {
    const none = new Uint8Array();
    const decoder: Preparer = {
      prepare: (z, blob, x, y) => {
        if (blob.byteLength > 8 * 2 ** 20) throw new BadTile('the file is too large');
        return pool.prepare(z + PICTURE, blob, x, y);
      },
      // The workers belong to the map.
      close() {},
    };
    this.loader = new TileLoader(p.url, headers, decoder, {
      ready: (z, x, y, rgba) => sink.tile(z, x, y, rgba),
      empty: (z, x, y) => sink.tile(z, x, y, none),
      broken: (z, x, y) => sink.tile(z, x, y, none),
      error: (e) => sink.error({ ...e, message: `Image overlay: ${e.message}` }),
    }, request, undefined, PARALLEL);
    if (sink.late) this.timer = setTimeout(sink.late, LATE);
  }

  update(wanted: Uint32Array): void {
    this.loader.update(wanted);
  }

  retryNow(): void {
    this.loader.retryNow();
  }

  close(): void {
    clearTimeout(this.timer);
    this.loader.close();
  }
}
