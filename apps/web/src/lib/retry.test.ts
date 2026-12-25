import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ApiError } from './api';
import { catalogTry, marksTry, nextTry, PAUSES } from './retry';

const preparing = (after: number | null = null) => new ApiError('preparing', 503, '', after);

it('waits longer each time, as long as the server asks, and not for ever', () => {
  const pauses = PAUSES.map((_, i) => nextTry(preparing(), i)!);
  expect(pauses).toEqual([...pauses].sort((a, b) => a - b));
  expect(new Set(pauses).size).toBeGreaterThan(4);
  expect(nextTry(preparing(), PAUSES.length)).toBeNull();
  expect(nextTry(preparing(10), 0)).toBe(10_000);
  expect(nextTry(preparing(10), 6)).toBe(60_000);
  expect(nextTry(preparing(3600), 0)).toBeNull();
});

it('does not come back by itself to a server that is overloaded', () => {
  for (const [code, status] of [['overloaded', 503], ['timeout', 503], ['source_unavailable', 503], ['offline', 0], ['not_found', 404]] as const)
    expect(nextTry(new ApiError(code, status, '', 1), 0), code).toBeNull();
  expect(nextTry(new Error('preparing'), 0)).toBeNull();
  const limited = (after: number | null) => new ApiError('rate_limited', 429, '', after);
  expect([0, 2, 3].map((n) => nextTry(limited(1), n))).toEqual([1000, 1000, null]);
  expect([nextTry(limited(null), 0), nextTry(limited(60), 0)]).toEqual([null, null]);
});

it('asks for the first catalogue soon but later each time, and not before the server wants to be asked', () => {
  const busy = (after: number | null = null) => new ApiError('overloaded', 503, '', after);
  expect([0, 1, 2, 3, 50].map((i) => catalogTry(busy(), i, false, 0))).toEqual([2000, 4000, 8000, 15_000, 60_000]);
  expect(catalogTry(busy(), 1, false, 1)).toBe(5000);
  expect([catalogTry(busy(20), 0, false, 0), catalogTry(busy(90), 0, true, 0), catalogTry(busy(1e9), 0, false, 0)]).toEqual([20_000, 90_000, 3_600_000]);
  // With the layers on the map there is no hurry, and other errors do not pass by themselves.
  expect(catalogTry(busy(), 0, true, 0)).toBe(60_000);
  expect(catalogTry(new ApiError('forbidden', 403, ''), 0, false, 0)).toBe(60_000);
  expect(catalogTry(preparing(), 0, true, 0)).toBe(2000);
});

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
async function hook(load: (s: AbortSignal) => Promise<string>) {
  const { useLoad } = await import('./data');
  return renderHook(({ id }: { id: string | null }) => useLoad(id, load), { initialProps: { id: 'a' as string | null } });
}

beforeEach(() => void (vi.useFakeTimers(), vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {} }))));
afterEach(() => void (cleanup(), vi.useRealTimers(), vi.unstubAllGlobals()));

it('shows the answer as soon as the server has it, without a flash of loading', async () => {
  const load = vi.fn().mockRejectedValueOnce(preparing(10)).mockRejectedValueOnce(preparing(10)).mockResolvedValue('card');
  const { result } = await hook(load);
  await pass(0);
  expect(result.current).toMatchObject({ waiting: true, loading: false, error: { code: 'preparing' } });
  await pass(9_900);
  expect(load).toHaveBeenCalledTimes(1);
  await pass(200);
  expect(load).toHaveBeenCalledTimes(2);
  expect(result.current).toMatchObject({ waiting: true, loading: false });
  await pass(10_000);
  expect(result.current).toMatchObject({ data: 'card', error: null, waiting: false });
  await pass(600_000);
  expect(load).toHaveBeenCalledTimes(3);
});

it('gives up after the last try, and a press begins anew', async () => {
  const load = vi.fn().mockRejectedValue(preparing());
  const { result } = await hook(load);
  await pass(600_000);
  expect(load).toHaveBeenCalledTimes(PAUSES.length + 1);
  expect(result.current).toMatchObject({ waiting: false, error: { code: 'preparing' } });
  act(() => result.current.reload());
  await pass(0);
  expect(load).toHaveBeenCalledTimes(PAUSES.length + 2);
  expect(result.current.waiting).toBe(true);
});

it('stops when another thing is chosen or the card is closed', async () => {
  const signals: AbortSignal[] = [];
  const load = vi.fn((s: AbortSignal) => (signals.push(s), Promise.reject(preparing())));
  const { rerender, unmount } = await hook(load);
  await pass(0);
  rerender({ id: null });
  await pass(600_000);
  expect(load).toHaveBeenCalledTimes(1);
  expect(signals[0]!.aborted).toBe(true);
  rerender({ id: 'b' });
  await pass(0);
  expect(load).toHaveBeenCalledTimes(2);
  unmount();
  await pass(600_000);
  expect(load).toHaveBeenCalledTimes(2);
});

it('asks once when the answer is another error, also after a wait', async () => {
  const load = vi.fn().mockRejectedValueOnce(preparing()).mockRejectedValue(new ApiError('overloaded', 503, '', 1));
  const { result } = await hook(load);
  await pass(600_000);
  expect(load).toHaveBeenCalledTimes(2);
  expect(result.current).toMatchObject({ waiting: false, error: { code: 'overloaded' } });
});

it('waits for a short limit without a word, and tells only when it does not end', async () => {
  const limited = new ApiError('rate_limited', 429, '', 1);
  const load = vi.fn().mockRejectedValueOnce(limited).mockResolvedValue('found');
  const { result } = await hook(load);
  await pass(500);
  expect(result.current).toMatchObject({ loading: true, error: null });
  await pass(1000);
  expect(result.current).toMatchObject({ loading: false, error: null, data: 'found' });
  load.mockRejectedValue(limited);
  act(() => result.current.reload());
  await pass(60_000);
  expect(load).toHaveBeenCalledTimes(6);
  expect(result.current).toMatchObject({ loading: false, error: { code: 'rate_limited' } });
});

it('marks that ran out of time are asked for soon, a busy server is not', () => {
  const failed = (code: string, after: number | null = null) => new ApiError(code, 503, '', after);
  expect([0, 1, 2, 3, 50].map((n) => marksTry(failed('timeout', 5), n, 0))).toEqual([5000, 10_000, 20_000, 20_000, 20_000]);
  expect([marksTry(failed('timeout', 90), 0, 0), marksTry(failed('overloaded', 1), 0, 0), marksTry(failed('rate_limited', 60), 0, 0)]).toEqual([90_000, 20_000, 60_000]);
  expect([marksTry(failed('preparing', 5), 0), marksTry(failed('preparing', 5), 99)]).toEqual([5000, null]);
});
