const TABLE = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let k = 0; k < 8; k++) n = n & 1 ? (n >>> 1) ^ 0xedb88320 : n >>> 1;
  return n >>> 0;
});
export function crc32(b: Uint8Array): number {
  let c = 0xffffffff;
  for (const x of b) c = TABLE[(c ^ x) & 255]! ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
/** A ZIP with its files as they are: pictures are packed already, and the rest is small. */
export function zipOf(files: readonly { name: string; data: Uint8Array | string }[]): Uint8Array {
  const out: Uint8Array[] = [];
  const list: Uint8Array[] = [];
  let at = 0;
  for (const f of files) {
    const name = new TextEncoder().encode(f.name);
    const data = typeof f.data === 'string' ? new TextEncoder().encode(f.data) : f.data;
    const head = (size: number, sign: number) => {
      const b = new Uint8Array(size + name.length);
      const v = new DataView(b.buffer);
      v.setUint32(0, sign, true);
      b.set(name, size);
      return [b, v] as const;
    };
    const crc = crc32(data);
    /** Version, flags (names in UTF-8), method, time and date (1980-01-01), sizes. */
    const common = (v: DataView, o: number) => {
      v.setUint16(o, 20, true);
      v.setUint16(o + 2, 0x800, true);
      v.setUint16(o + 8, 0x21, true);
      v.setUint32(o + 10, crc, true);
      v.setUint32(o + 14, data.length, true);
      v.setUint32(o + 18, data.length, true);
      v.setUint16(o + 22, name.length, true);
    };
    const [local, a] = head(30, 0x04034b50);
    common(a, 4);
    const [central, c] = head(46, 0x02014b50);
    c.setUint16(4, 20, true);
    common(c, 6);
    c.setUint32(42, at, true);
    out.push(local, data);
    list.push(central);
    at += local.length + data.length;
  }
  const size = list.reduce((n, b) => n + b.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, files.length, true);
  end.setUint16(10, files.length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, at, true);
  const all = new Uint8Array(at + size + 22);
  let to = 0;
  for (const b of [...out, ...list, new Uint8Array(end.buffer)]) {
    all.set(b, to);
    to += b.length;
  }
  return all;
}
