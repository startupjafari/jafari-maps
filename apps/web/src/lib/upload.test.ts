import { describe, expect, it } from 'vitest';
import { ApiError } from './api';
import { CHUNK, sendFile, type Transport } from './upload';

const size = CHUNK * 2 + 100;
const file = new Blob([new Uint8Array(size)]);

/** A server that keeps what it was given and can fail on request. */
function server(o: { failAt?: (n: number) => ApiError | 'after' | undefined; gone?: boolean } = {}) {
  let have = 0;
  let puts = 0;
  const log: number[] = [];
  const t: Transport = {
    async put(offset, chunk) {
      const f = o.failAt?.(++puts);
      if (f instanceof ApiError) throw f;
      if (offset !== have) throw new ApiError('bad_offset', 409, '');
      log.push(offset);
      have += chunk.size;
      if (f === 'after') throw new ApiError('offline', 0, '');
      return have;
    },
    offset: async () => (o.gone || have >= size ? null : have),
    wait: async () => {},
  };
  return { t, log, have: () => have };
}
const run = (s: ReturnType<typeof server>, start = 0) => {
  const seen: { offset: number; waiting: boolean }[] = [];
  return sendFile(file, start, s.t, (e) => seen.push(e), new AbortController().signal).then(() => seen);
};

describe('upload', () => {
  it('sends the file in order', async () => {
    const s = server();
    const seen = await run(s);
    expect(s.log).toEqual([0, CHUNK, CHUNK * 2]);
    expect(seen.at(-1)).toEqual({ offset: size, waiting: false });
  });
  it('goes on after a break without sending a part twice', async () => {
    const s = server({ failAt: (n) => (n === 2 ? 'after' : n === 3 ? new ApiError('overloaded', 503, '') : undefined) });
    const seen = await run(s);
    expect(s.log).toEqual([0, CHUNK, CHUNK * 2]);
    expect(s.have()).toBe(size);
    expect(seen.some((e) => e.waiting)).toBe(true);
  });
  it('takes the offset of the server when they disagree', async () => {
    const s = server();
    await run(s, CHUNK);
    expect(s.log).toEqual([0, CHUNK, CHUNK * 2]);
  });
  it('is done when only the last answer was lost', async () => {
    const s = server({ failAt: (n) => (n === 3 ? 'after' : undefined) });
    await run(s);
    expect(s.have()).toBe(size);
  });
  it('stops on a refusal and on a lost upload', async () => {
    await expect(run(server({ failAt: () => new ApiError('no_space', 507, '') }))).rejects.toMatchObject({ code: 'no_space' });
    await expect(run(server({ failAt: () => new ApiError('data_locked', 403, '') }))).rejects.toMatchObject({ code: 'data_locked' });
    await expect(run(server({ failAt: (n) => (n === 1 ? new ApiError('offline', 0, '') : undefined), gone: true }))).rejects.toMatchObject({ code: 'upload_gone' });
  });
});
