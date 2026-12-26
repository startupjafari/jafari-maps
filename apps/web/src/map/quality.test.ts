import { beforeEach, expect, it, vi } from 'vitest';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
import { AutoQuality, type Learnt, remembered } from './quality';

const DAY = 86_400_000;
const run = (q: AutoQuality, gap: number, judgements: number, whole = true) => Array.from({ length: judgements * 40 }, () => q.frame(gap, whole)).filter(Boolean).length;
const from = (profile: Learnt['profile'], now = { at: 0 }) => new AutoQuality({ profile, failed: null }, () => now.at);
beforeEach(() => localStorage.clear());

it('steps down when the map stutters for long, not at once', () => {
  const q = from('balanced');
  expect(run(q, 50, 2)).toBe(0);
  expect(run(q, 50, 1)).toBe(1);
  expect(q.learnt.profile).toBe('performance');
  expect(run(from('balanced'), 90, 2), 'hardly moves: sooner').toBe(1);
  expect(run(q, 90, 20), 'there is nothing below').toBe(0);
});

it('steps up while there is room, and does not come back to what was too much', () => {
  const now = { at: 1000 };
  const q = from('performance', now);
  expect(run(q, 16.7, 18)).toBe(2);
  expect(q.learnt.profile).toBe('ultra');
  run(q, 30, 2);
  expect(q.learnt).toEqual({ profile: 'balanced', failed: { profile: 'ultra', at: 1000 } });
  expect(run(q, 16.7, 60)).toBe(0);
  now.at += 8 * DAY;
  expect(run(q, 16.7, 9)).toBe(1);
});

it('stays when frames are fair, when pixels were given up, and over pauses', () => {
  expect(run(from('balanced'), 25, 50)).toBe(0);
  expect(run(from('balanced'), 16.7, 50, false)).toBe(0);
  expect(run(from('balanced'), 5000, 50)).toBe(0);
});

it('steps down at once when the map waits for the GPU for long', () => {
  const q = from('ultra');
  const stall = () => q.frame(900, true, true);
  expect([stall(), stall(), stall()]).toEqual([false, false, true]);
  expect(q.learnt).toMatchObject({ profile: 'balanced', failed: { profile: 'ultra' } });
  expect([stall(), stall(), stall()].at(-1)).toBe(true);
  expect(q.learnt.profile).toBe('performance');
  expect([stall(), stall(), stall()].at(-1), 'there is nothing below').toBe(false);
});

it('remembers, and takes nothing that is broken', () => {
  expect(remembered().profile).toBe('balanced');
  localStorage.setItem('jm.quality', JSON.stringify({ profile: 'ultra', failed: { profile: 'max', at: 'x' } }));
  expect(remembered()).toEqual({ profile: 'ultra', failed: null });
  localStorage.setItem('jm.quality', '{"profile":"best"}');
  expect(remembered().profile).toBe('balanced');
});
