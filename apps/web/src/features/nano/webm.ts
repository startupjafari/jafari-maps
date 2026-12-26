/** A small writer of WebM files (RFC 9559) for browsers that have no H.264: one track of VP9 or VP8 and, if there is a voice, one of Opus. */

type Bytes = Uint8Array<ArrayBuffer>;
const join = (parts: readonly Uint8Array[]): Bytes => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
};
const uint = (v: number): Bytes => {
  const out: number[] = [];
  do {
    out.unshift(v % 256);
    v = Math.floor(v / 256);
  } while (v);
  return Uint8Array.from(out);
};
/** A length in eight bytes, which is always allowed. */
const length = (n: number): Bytes => {
  const out = new Uint8Array(8);
  new DataView(out.buffer).setBigUint64(0, (1n << 56n) | BigInt(n));
  return out;
};
const el = (id: number, ...body: Uint8Array[]) => join([uint(id), length(body.reduce((n, p) => n + p.length, 0)), ...body]);
const float = (v: number) => {
  const out = new Uint8Array(8);
  new DataView(out.buffer).setFloat64(0, v);
  return out;
};
const text = (s: string) => new TextEncoder().encode(s);

/** The place of a piece in its cluster has 16 bits, ms. */
const CLUSTER = 5000;

export class WebM {
  private readonly parts: Blob[] = [];
  private open: Uint8Array[] = [];
  private from = 0;
  private size = 0;
  private readonly cues: { ms: number; at: number }[] = [];
  private head: Uint8Array | null = null;

  constructor(private readonly o: { width: number; height: number; codec: 'V_VP9' | 'V_VP8'; sound?: { rate: number; channels: number } | null }) {}

  describe(what: 'video' | 'audio', description: Uint8Array) {
    if (what === 'audio') this.head = description;
  }

  /** `at` in microseconds. */
  add(what: 'video' | 'audio', data: Uint8Array, at: number, key: boolean) {
    const ms = Math.max(0, Math.round(at / 1000));
    // Sound may come a little before the picture of the same moment.
    if (!this.open.length || (what === 'video' && key) || ms - this.from > CLUSTER) {
      this.put();
      this.from = ms;
      if (what === 'video' && key) this.cues.push({ ms, at: this.size });
    }
    const head = new Uint8Array(4);
    head[0] = what === 'video' ? 0x81 : 0x82;
    new DataView(head.buffer).setInt16(1, ms - this.from);
    head[3] = key ? 0x80 : 0;
    this.open.push(el(0xa3, head, data));
  }
  private put() {
    if (!this.open.length) return;
    const cluster = el(0x1f43b675, el(0xe7, uint(this.from)), ...this.open);
    this.parts.push(new Blob([cluster]));
    this.size += cluster.length;
    this.open = [];
  }

  finish(ms: number): Blob {
    this.put();
    if (!this.parts.length) throw new Error('There is no picture');
    const { width, height, codec, sound } = this.o;
    const video = el(0xae, el(0xd7, uint(1)), el(0x73c5, uint(1)), el(0x83, uint(1)), el(0x9c, uint(0)), el(0x86, text(codec)), el(0xe0, el(0xb0, uint(width)), el(0xba, uint(height))));
    const audio = sound && this.head ? [el(0xae, el(0xd7, uint(2)), el(0x73c5, uint(2)), el(0x83, uint(2)), el(0x9c, uint(0)), el(0x86, text('A_OPUS')), el(0x63a2, this.head), el(0xe1, el(0xb5, float(sound.rate)), el(0x9f, uint(sound.channels))))] : [];
    const info = el(0x1549a966, el(0x2ad7b1, uint(1_000_000)), el(0x4489, float(ms)), el(0x4d80, text('Jafari Maps')), el(0x5741, text('Jafari Maps')));
    const tracks = el(0x1654ae6b, video, ...audio);
    // Numbers of a fixed width: where the clusters begin depends on how long this table is.
    const wide = (v: number) => {
      const out = new Uint8Array(8);
      new DataView(out.buffer).setBigUint64(0, BigInt(v));
      return out;
    };
    const table = (start: number) => el(0x1c53bb6b, ...this.cues.map((c) => el(0xbb, el(0xb3, wide(c.ms)), el(0xb7, el(0xf7, uint(1)), el(0xf1, wide(start + c.at))))));
    const cues = table(info.length + tracks.length + table(0).length);
    const body = info.length + tracks.length + cues.length + this.size;
    const ebml = el(0x1a45dfa3, el(0x4286, uint(1)), el(0x42f7, uint(1)), el(0x42f2, uint(4)), el(0x42f3, uint(8)), el(0x4282, text('webm')), el(0x4287, uint(4)), el(0x4285, uint(2)));
    return new Blob([ebml, join([uint(0x18538067), length(body)]), info, tracks, cues, ...this.parts], { type: 'video/webm' });
  }
}
