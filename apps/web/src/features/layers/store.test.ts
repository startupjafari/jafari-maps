import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const answer = (status: number, body: object, after?: string) => () => Promise.resolve(new Response(JSON.stringify(body), { status, headers: after ? { 'retry-after': after } : {} }));
const busy = (after?: string) => answer(503, { error: { code: 'overloaded', message: '' } }, after);
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const ask = vi.fn<(url: string) => Promise<Response>>();

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal('fetch', ask);
  vi.spyOn(Math, 'random').mockReturnValue(0);
});
afterEach(() => void (vi.useRealTimers(), vi.unstubAllGlobals(), vi.restoreAllMocks()));

it('has the layers seconds after a busy server, which is not asked more often than it wants', async () => {
  const { datasets } = await import('../../lib/data');
  const { catalogStore, followCatalog } = await import('./store');
  ask.mockImplementationOnce(busy()).mockImplementationOnce(busy('10')).mockImplementation(answer(200, { layers: [] }));
  datasets.set({ current: { id: 'world', version: '261221' } as never });
  const stop = followCatalog();
  await pass(0);
  expect([ask.mock.calls.length, catalogStore.get().error?.code]).toEqual([1, 'overloaded']);
  await pass(1000);
  expect(ask).toHaveBeenCalledTimes(2);
  // Coming back to the page is no reason to ask earlier.
  document.dispatchEvent(new Event('visibilitychange'));
  await pass(9900);
  expect(ask).toHaveBeenCalledTimes(2);
  await pass(200);
  expect(catalogStore.get()).toMatchObject({ catalog: { layers: [] }, error: null });
  await pass(59_000);
  expect(ask).toHaveBeenCalledTimes(3);
  await pass(1000);
  expect(ask).toHaveBeenCalledTimes(4);
  stop();
  await pass(600_000);
  expect(ask).toHaveBeenCalledTimes(4);
});
