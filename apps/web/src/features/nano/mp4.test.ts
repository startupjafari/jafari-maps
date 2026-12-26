// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { Mp4 } from './mp4';

const read = (data: Uint8Array) => {
  const v = new DataView(data.buffer, data.byteOffset);
  const NESTED = new Set(['moov', 'trak', 'mdia', 'minf', 'stbl', 'dinf']);
  const out: { name: string; at: number; size: number }[] = [];
  const walk = (at: number, end: number, path: string) => {
    while (at < end) {
      const size = v.getUint32(at);
      const name = path + String.fromCharCode(...data.subarray(at + 4, at + 8));
      expect(size).toBeGreaterThanOrEqual(8);
      expect(at + size).toBeLessThanOrEqual(end);
      out.push({ name, at, size });
      if (NESTED.has(name.slice(path.length))) walk(at + 8, at + size, `${name}/`);
      at += size;
    }
  };
  walk(0, data.length, '');
  return { v, boxes: out, of: (name: string, n = 0) => out.filter((b) => b.name === name)[n]! };
};
const make = async (m: Mp4, ms: number) => read(new Uint8Array(await m.finish(ms).arrayBuffer()));
const STBL = 'moov/trak/mdia/minf/stbl';
const piece = (n: number, mark: number) => new Uint8Array(n).fill(mark);

describe('a film', () => {
  it('has its table first, and the table leads to the pictures', async () => {
    const m = new Mp4({ width: 1920, height: 1080, sound: { rate: 48_000, channels: 1, bitrate: 96_000 } });
    m.describe('video', piece(30, 1), { primaries: 'bt709', transfer: 'bt709', matrix: 'bt709', fullRange: false });
    m.describe('audio', new Uint8Array([0x11, 0x88]));
    for (let i = 0; i < 60; i++) {
      m.add('video', piece(100 + i, i), (i * 1e6) / 30, i % 30 === 0);
      if (i % 30 === 29) for (let k = 0; k < 47; k++) m.add('audio', piece(7, 200), (((i - 29) / 30) * 47 + k) * (1024 / 48_000) * 1e6, true);
    }
    const f = await make(m, 2000);
    expect(f.boxes.filter((b) => !b.name.includes('/')).map((b) => b.name)).toEqual(['ftyp', 'moov', 'mdat']);
    const table = f.of(`${STBL}/stco`);
    expect(f.v.getUint32(table.at + 12)).toBe(2);
    const mdat = f.of('mdat');
    expect(f.v.getUint32(table.at + 16)).toBe(mdat.at + 8);
    // The second second of the picture, after the sound of the first.
    expect(f.v.getUint8(f.v.getUint32(table.at + 20))).toBe(30);
    expect(f.v.getUint8(f.v.getUint32(f.of(`${STBL}/stco`, 1).at + 16))).toBe(200);
    // Sixty samples of 1/30 s.
    const stts = f.of(`${STBL}/stts`);
    expect([12, 16, 20].map((x) => f.v.getUint32(stts.at + x))).toEqual([1, 60, 3000]);
    const keys = f.of(`${STBL}/stss`);
    expect([12, 16, 20].map((x) => f.v.getUint32(keys.at + x))).toEqual([2, 1, 31]);
    expect(f.boxes.some((b) => b.name.endsWith('ctts'))).toBe(false);
  });

  it('pieces that are decoded in another order than they are seen', async () => {
    const m = new Mp4({ width: 320, height: 240 });
    m.describe('video', piece(8, 1));
    for (const i of [0, 2, 1, 3]) m.add('video', piece(4, i), (i * 1e6) / 30, i === 0);
    const f = await make(m, 133);
    const ctts = f.of(`${STBL}/ctts`);
    expect(f.v.getUint32(ctts.at + 12)).toBe(4);
    expect([0, 1, 2, 3].map((i) => f.v.getInt32(ctts.at + 20 + i * 8))).toEqual([0, 3000, -3000, 0]);
  });

  it('nothing is no film', () => {
    expect(() => new Mp4({ width: 320, height: 240 }).finish(0)).toThrow();
    expect(() => new Mp4({ width: 320, height: 240 }).add('audio', piece(1, 1), 0, true)).toThrow();
  });
});
