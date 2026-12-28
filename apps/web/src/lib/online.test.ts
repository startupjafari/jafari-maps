import { afterEach, expect, it, vi } from 'vitest';

afterEach(() => vi.unstubAllGlobals());

it('a server on a closed network is not lost', async () => {
  const on = new Map<string, () => void>();
  let answers = true;
  const web = { onLine: false };
  vi.stubGlobal('matchMedia', () => ({ matches: false }));
  vi.stubGlobal('navigator', web);
  vi.stubGlobal('window', globalThis);
  vi.stubGlobal('addEventListener', (n: string, f: () => void) => on.set(n, f));
  vi.stubGlobal('removeEventListener', (n: string) => on.delete(n));
  vi.stubGlobal('fetch', async () => {
    if (!answers) throw new TypeError('failed');
    return { status: 200 };
  });
  const { followServer, isReached } = await import('./media');
  const told = vi.fn();
  const stop = followServer(told);
  const settled = () => new Promise((r) => setTimeout(r, 5));
  await settled();
  expect(isReached()).toBe(true);
  answers = false;
  on.get('offline')!();
  await settled();
  expect(isReached()).toBe(false);
  expect(told).toHaveBeenCalledTimes(1);
  web.onLine = true;
  on.get('online')!();
  await settled();
  expect(isReached()).toBe(true);
  stop();
  expect(on.size).toBe(0);
});
