import type { LngLat } from '@jafari/maps';
import { ownDict } from '../../i18n/nano-own';
import { settings } from '../../lib/settings';
import { type Book, type Cell, one } from './own-read';

/* Where a photo was taken, by what the camera has written into it (Exif 2.32, CIPA DC-008). The picture is read here and goes nowhere. */

export interface Shot {
  at: LngLat | null;
  /** By the clock of the camera, `2026-05-09T14:30`. */
  taken: string | null;
  /** Metres over the sea. */
  height: number | null;
  /** Where the camera looked, degrees from the north. */
  looks: number | null;
  camera: string | null;
}
const NOTHING: Shot = { at: null, taken: null, height: null, looks: null, camera: null };

export function readExif(b: Uint8Array): Shot {
  // In a JPEG, a HEIC, a WebP and a PNG alike the block begins with the order of its bytes, 42 and where its first list is.
  for (let i = 0; i + 8 < b.length; i++) {
    const little = b[i] === 0x49 && b[i + 1] === 0x49 && b[i + 2] === 0x2a && b[i + 3] === 0;
    const big = b[i] === 0x4d && b[i + 1] === 0x4d && b[i + 2] === 0 && b[i + 3] === 0x2a;
    if (!little && !big) continue;
    const shot = blockAt(b.subarray(i, i + 262_144), little);
    if (shot) return shot;
  }
  return NOTHING;
}
function blockAt(b: Uint8Array, little: boolean): Shot | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  type Entry = { type: number; n: number; at: number };
  const list = (at: number): Map<number, Entry> | null => {
    if (at < 8 || at + 2 > b.length) return null;
    const n = v.getUint16(at, little);
    if (!n || n > 500 || at + 2 + n * 12 > b.length) return null;
    const out = new Map<number, Entry>();
    for (let i = 0; i < n; i++) {
      const e = at + 2 + i * 12;
      const [type, count] = [v.getUint16(e + 2, little), v.getUint32(e + 4, little)];
      const size = count * ([0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8][type] ?? 1);
      out.set(v.getUint16(e, little), { type, n: count, at: size <= 4 ? e + 8 : v.getUint32(e + 8, little) });
    }
    return out;
  };
  const numbers = (e: Entry | undefined): number[] | null => {
    if (!e || e.n > 8) return null;
    const size = e.type === 5 || e.type === 10 ? 8 : e.type === 3 ? 2 : e.type === 4 ? 4 : 1;
    if (e.at + size * e.n > b.length) return null;
    return Array.from({ length: e.n }, (_, i) => {
      const at = e.at + i * size;
      return e.type === 5 ? v.getUint32(at, little) / v.getUint32(at + 4, little) : e.type === 10 ? v.getInt32(at, little) / v.getInt32(at + 4, little) : size === 2 ? v.getUint16(at, little) : size === 4 ? v.getUint32(at, little) : b[at]!;
    });
  };
  const words = (e: Entry | undefined) => (e?.type === 2 && e.at + e.n <= b.length && e.n < 200 ? new TextDecoder().decode(b.subarray(e.at, e.at + e.n)).replace(/\0.*$/s, '').trim() || null : null);
  const main = list(v.getUint32(4, little));
  // Chance bytes: a real block has one of these.
  if (!main || ![0x8825, 0x8769, 0x0110, 0x0132, 0x0112].some((t) => main.has(t))) return null;
  const under = (tag: number) => {
    const at = numbers(main.get(tag))?.[0];
    return at === undefined ? null : list(at);
  };
  const [gps, more] = [under(0x8825), under(0x8769)];
  const angle = (tag: number) => {
    const d = numbers(gps?.get(tag));
    if (!d || d.length < 3 || !d.every(Number.isFinite)) return null;
    return (d[0]! + d[1]! / 60 + d[2]! / 3600) * (/^[SW]/i.test(words(gps!.get(tag - 1)) ?? '') ? -1 : 1);
  };
  const [lat, lon] = [angle(2), angle(4)];
  const when = /^(\d{4}):(\d\d):(\d\d) (\d\d):(\d\d)/.exec(words(more?.get(0x9003)) ?? words(main.get(0x0132)) ?? '');
  const height = numbers(gps?.get(6))?.[0];
  const looks = numbers(gps?.get(17))?.[0];
  return {
    // A camera that knows nothing yet writes noughts.
    at: lat !== null && lon !== null && (lat || lon) && Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? [lon, lat] : null,
    taken: when && Number(when[1]) > 1900 ? `${when[1]}-${when[2]}-${when[3]}T${when[4]}:${when[5]}` : null,
    height: height !== undefined && Number.isFinite(height) ? Math.round(height * (numbers(gps?.get(5))?.[0] === 1 ? -1 : 1)) : null,
    looks: looks !== undefined && looks >= 0 && looks <= 360 ? Math.round(looks) : null,
    camera: [words(main.get(0x010f)), words(main.get(0x0110))].filter(Boolean).join(' ') || null,
  };
}

/** A table of photos: those without a place are rows as well, so that it is seen which they are. */
export async function readPhotos(files: readonly { name: string; bytes: Uint8Array }[]): Promise<Book> {
  const d = ownDict[settings.get().language].photo;
  const shots = files.map((f) => ({ name: f.name, ...readExif(f.bytes) }));
  return one({
    rows: [[d.name, d.taken, d.height, d.looks, d.camera], ...shots.map((s): Cell[] => [s.name, s.taken, s.height, s.looks, s.camera])],
    at: [null, ...shots.map((s) => s.at)], comma: 'decimal', skipped: 0,
  });
}
