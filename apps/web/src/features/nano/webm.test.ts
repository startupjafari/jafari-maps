// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { WebM } from './webm';

const read = (d: Uint8Array) => {
  const v = new DataView(d.buffer);
  const out: { id: number; at: number; body: number; size: number }[] = [];
  const walk = (at: number, end: number) => {
    while (at < end) {
      const n = Math.clz32(d[at]!) - 23;
      let id = 0;
      for (let i = 0; i < n; i++) id = id * 256 + d[at + i]!;
      const size = Number(v.getBigUint64(at + n) & ((1n << 56n) - 1n));
      const body = at + n + 8;
      expect(body + size).toBeLessThanOrEqual(end);
      out.push({ id, at, body, size });
      if ([0x18538067, 0x1c53bb6b, 0xbb, 0xb7, 0x1f43b675, 0x1654ae6b].includes(id)) walk(body, body + size);
      at = body + size;
    }
  };
  walk(0, d.length);
  return { v, of: (id: number) => out.filter((e) => e.id === id) };
};

describe('a film without H.264', () => {
  it('its table leads to the clusters', async () => {
    const m = new WebM({ width: 640, height: 360, codec: 'V_VP9', sound: { rate: 48_000, channels: 1 } });
    m.describe('audio', new Uint8Array(19));
    for (let i = 0; i < 90; i++) {
      m.add('video', new Uint8Array(50).fill(i), (i * 1e6) / 30, i % 60 === 0);
      m.add('audio', new Uint8Array(5), (i * 1e6) / 30, true);
    }
    const f = read(new Uint8Array(await m.finish(3000).arrayBuffer()));
    const segment = f.of(0x18538067)[0]!;
    const clusters = f.of(0x1f43b675);
    expect(clusters).toHaveLength(2);
    expect(f.of(0xf1).map((c) => Number(f.v.getBigUint64(c.body)) + segment.body)).toEqual(clusters.map((c) => c.at));
    expect(f.of(0xa3)).toHaveLength(180);
    expect(f.of(0xae)).toHaveLength(2);
    // The second cluster begins at two seconds.
    expect(f.v.getUint16(f.of(0xe7)[1]!.body)).toBe(2000);
  });
  it('nothing is no film', () => expect(() => new WebM({ width: 2, height: 2, codec: 'V_VP8' }).finish(0)).toThrow());
});
