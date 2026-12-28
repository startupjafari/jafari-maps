/** A small writer of MP4 files (ISO/IEC 14496-12): one track of H.264 and, if there is a voice, one of AAC. */

type Bytes = Uint8Array<ArrayBuffer>;
const text = (s: string) => Uint8Array.from(s, (c) => c.charCodeAt(0));
/** Numbers of so many bytes each, the first byte first. */
const ints = (size: 1 | 2 | 4 | 8, ...v: number[]): Bytes => {
  const out = new Uint8Array(size * v.length);
  const view = new DataView(out.buffer);
  v.forEach((n, i) => {
    if (size === 1) view.setUint8(i, n);
    else if (size === 2) view.setInt16(i * 2, n);
    else if (size === 4) view.setInt32(i * 4, n);
    else view.setBigUint64(i * 8, BigInt(n));
  });
  return out;
};
const join = (parts: readonly Uint8Array[]): Bytes => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
};
const box = (name: string, ...parts: Uint8Array[]) => {
  const body = join(parts);
  return join([ints(4, body.length + 8), text(name), body]);
};
const full = (name: string, version: number, flags: number, ...parts: Uint8Array[]) => box(name, ints(4, (version << 24) | flags), ...parts);
const MATRIX = ints(4, 0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000);
/** English: the voice is told of in the title. */
const LANGUAGE = 0x55c4;

export interface Colors {
  primaries?: string | null;
  transfer?: string | null;
  matrix?: string | null;
  fullRange?: boolean | null;
}
const CODES: Record<string, number> = { bt709: 1, bt470bg: 5, smpte170m: 6, 'iec61966-2-1': 13 };

interface Sample {
  size: number;
  /** In units of the track. */
  at: number;
  key: boolean;
}
interface Track {
  scale: number;
  samples: Sample[];
  /** Where a run of samples begins in the file, and how many there are in it. */
  chunks: { at: number; n: number }[];
}
const runs = (v: readonly number[]) => {
  const out: [n: number, value: number][] = [];
  for (const x of v) {
    const last = out.at(-1);
    if (last && last[1] === x) last[0]++;
    else out.push([1, x]);
  }
  return out;
};

export const VIDEO_SCALE = 90_000;
/** Pieces of this size leave the memory of the page for that of the browser, which may put them on the disk, bytes. */
const PIECE = 4_000_000;

export class Mp4 {
  private readonly parts: Blob[] = [];
  private open: Uint8Array[] = [];
  private held = 0;
  private size = 0;
  private last: Track | null = null;
  private readonly video: Track = { scale: VIDEO_SCALE, samples: [], chunks: [] };
  private readonly audio: Track | null;
  private avcc: Uint8Array | null = null;
  private asc: Uint8Array | null = null;
  private colors: Colors | null = null;

  constructor(private readonly o: { width: number; height: number; sound?: { rate: number; channels: number; bitrate: number } | null }) {
    this.audio = o.sound ? { scale: o.sound.rate, samples: [], chunks: [] } : null;
  }

  /** What the encoders tell with their first piece. */
  describe(what: 'video' | 'audio', description: Uint8Array, colors?: Colors | null) {
    if (what === 'audio') this.asc = description;
    else {
      this.avcc = description;
      this.colors = colors ?? null;
    }
  }

  /** `at` in microseconds, as the encoders count. */
  add(what: 'video' | 'audio', data: Uint8Array, at: number, key: boolean) {
    const track = what === 'video' ? this.video : this.audio;
    if (!track) throw new Error('This film has no sound');
    if (this.last !== track) track.chunks.push({ at: this.size, n: 0 });
    this.last = track;
    track.chunks.at(-1)!.n++;
    track.samples.push({ size: data.length, at: Math.round((at * track.scale) / 1e6), key });
    this.open.push(data);
    this.size += data.length;
    this.held += data.length;
    if (this.held >= PIECE) this.put();
  }
  private put() {
    if (this.open.length) this.parts.push(new Blob([join(this.open)]));
    this.open = [];
    this.held = 0;
  }

  /** `ms`: how long the film is. */
  finish(ms: number): Blob {
    this.put();
    if (!this.avcc || !this.video.samples.length) throw new Error('There is no picture');
    const start = box('ftyp', text('isom'), ints(4, 0x200), text('isomiso2avc1mp41'));
    // The table stands before the pictures, so that a film may be played while it is loaded; its size does not depend on the places in it.
    const wide = this.size + 200_000 + this.video.samples.length * 24 > 0xffffffff;
    const head = wide ? 16 : 8;
    const offset = start.length + this.moov(ms, 0, wide).length + head;
    const mdat = wide ? join([ints(4, 1), text('mdat'), ints(8, this.size + 16)]) : join([ints(4, this.size + 8), text('mdat')]);
    return new Blob([start, this.moov(ms, offset, wide), mdat, ...this.parts], { type: 'video/mp4' });
  }

  private moov(ms: number, offset: number, wide: boolean) {
    const tracks = [this.trak(1, this.video, ms, offset, wide)];
    if (this.audio?.samples.length && this.asc) tracks.push(this.trak(2, this.audio, ms, offset, wide));
    return box('moov', full('mvhd', 0, 0, ints(4, 0, 0, 1000, Math.round(ms), 0x10000), ints(2, 0x100, 0), ints(4, 0, 0), MATRIX, ints(4, 0, 0, 0, 0, 0, 0, tracks.length + 1)), ...tracks);
  }

  private trak(id: number, t: Track, ms: number, offset: number, wide: boolean) {
    const video = t === this.video;
    const { width, height } = this.o;
    const end = Math.round((ms * t.scale) / 1000);
    // Pieces come in the order they are decoded in; the times of that order are those of the film sorted.
    const order = t.samples.map((s) => s.at).sort((a, b) => a - b);
    const lengths = order.map((at, i) => Math.max(1, (order[i + 1] ?? Math.max(end, at + 1)) - at));
    // An encoder of sound begins with what belongs to no moment of the film, or its last piece reaches over the end.
    if (!video) lengths.fill(1024);
    const total = lengths.reduce((a, b) => a + b, 0);
    const shifts = t.samples.map((s, i) => s.at - order[i]!);
    return box(
      'trak',
      full('tkhd', 0, 3, ints(4, 0, 0, id, 0, Math.round(ms), 0, 0), ints(2, 0, 0, video ? 0 : 0x100, 0), MATRIX, ints(4, video ? width << 16 : 0, video ? height << 16 : 0)),
      box(
        'mdia',
        full('mdhd', 0, 0, ints(4, 0, 0, t.scale, total), ints(2, LANGUAGE, 0)),
        full('hdlr', 0, 0, ints(4, 0), text(video ? 'vide' : 'soun'), ints(4, 0, 0, 0), text(video ? 'Picture\0' : 'Voice\0')),
        box(
          'minf',
          video ? full('vmhd', 0, 1, ints(2, 0, 0, 0, 0)) : full('smhd', 0, 0, ints(2, 0, 0)),
          box('dinf', full('dref', 0, 0, ints(4, 1), full('url ', 0, 1))),
          box(
            'stbl',
            full('stsd', 0, 0, ints(4, 1), video ? this.avc1() : this.mp4a()),
            full('stts', 0, 0, ...counted(runs(lengths))),
            ...(shifts.some((s) => s) ? [full('ctts', 1, 0, ...counted(runs(shifts)))] : []),
            ...(video ? [full('stss', 0, 0, ints(4, t.samples.filter((s) => s.key).length), ints(4, ...t.samples.flatMap((s, i) => (s.key ? [i + 1] : []))))] : []),
            full('stsc', 0, 0, ints(4, t.chunks.length), ints(4, ...t.chunks.flatMap((c, i) => [i + 1, c.n, 1]))),
            full('stsz', 0, 0, ints(4, 0, t.samples.length), ints(4, ...t.samples.map((s) => s.size))),
            full(wide ? 'co64' : 'stco', 0, 0, ints(4, t.chunks.length), ints(wide ? 8 : 4, ...t.chunks.map((c) => c.at + offset))),
          ),
        ),
      ),
    );
  }

  private avc1() {
    const { width, height } = this.o;
    const c = this.colors;
    const code = (v: string | null | undefined) => CODES[v ?? ''] ?? 1;
    const colr = c ? [box('colr', text('nclx'), ints(2, code(c.primaries), code(c.transfer), code(c.matrix)), ints(1, c.fullRange ? 0x80 : 0))] : [];
    return box('avc1', ints(4, 0), ints(2, 0, 1, 0, 0), ints(4, 0, 0, 0), ints(2, width, height), ints(4, 0x480000, 0x480000, 0), ints(2, 1), new Uint8Array(32), ints(2, 0x18, -1), box('avcC', this.avcc!), ...colr);
  }

  private mp4a() {
    const { rate, channels, bitrate } = this.o.sound!;
    const tag = (id: number, ...parts: Uint8Array[]) => {
      const body = join(parts);
      return join([ints(1, id, 0x80, 0x80, 0x80, body.length), body]);
    };
    const es = tag(3, ints(2, 2), ints(1, 0), tag(4, ints(1, 0x40, 0x15, 0, 0, 0), ints(4, bitrate, bitrate), tag(5, this.asc!)), tag(6, ints(1, 2)));
    return box('mp4a', ints(4, 0), ints(2, 0, 1), ints(4, 0, 0), ints(2, channels, 16, 0, 0), ints(4, rate * 65536), full('esds', 0, 0, es));
  }
}
const counted = (list: readonly (readonly [number, number])[]) => [ints(4, list.length), ints(4, ...list.flat())];
