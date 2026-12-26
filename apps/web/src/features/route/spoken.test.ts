import { expect, it, vi } from 'vitest';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
const { cue, rounded } = await import('./spoken');

it('speaks twice before a manoeuvre and not more', () => {
  const said = new Set<string>();
  const heard: string[] = [];
  for (let m = 1000; m >= 0; m -= 20) {
    const c = cue('car', { step: 3, metres: m }, said);
    if (c) {
      said.add(`3 ${c}`);
      heard.push(`${c} ${m}`);
    }
  }
  expect(heard).toEqual(['ready 440', 'now 80']);
  // The next one is too near for a word of warning.
  expect(cue('car', { step: 4, metres: 120 }, said)).toBeNull();
  expect(cue('car', { step: 4, metres: 85 }, said)).toBe('now');
  expect(cue('foot', { step: 4, metres: 85 }, new Set())).toBeNull();
  expect([rounded(287), rounded(42), rounded(4)]).toEqual([300, 40, 10]);
});
