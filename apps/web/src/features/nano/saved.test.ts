import { beforeEach, describe, expect, test, vi } from 'vitest';

vi.mock('@jafari/maps-ui', () => ({ toast: vi.fn() }));
vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {} }));
const box = new Map<string, string>();
vi.stubGlobal('localStorage', { getItem: (k: string) => box.get(k) ?? null, setItem: (k: string, v: string) => void box.set(k, v), removeItem: (k: string) => void box.delete(k) });

const fresh = async () => {
  vi.resetModules();
  return import('./saved');
};
beforeEach(() => box.clear());

describe('requests that are kept', () => {
  test('one is kept, found again after a reload, renamed and removed', async () => {
    const a = await fresh();
    a.toggleKept({ text: 'лети в Париж' });
    const b = await fresh();
    expect(b.saved.get().list).toEqual([{ text: 'лети в Париж', name: 'лети в Париж' }]);
    b.rename(b.saved.get().list[0]!, '  Мой\n Париж ');
    expect(b.saved.get().list[0]!.name).toBe('Мой Париж');
    // An empty name gives back the first one.
    b.rename(b.saved.get().list[0]!, ' ');
    expect(b.saved.get().list[0]!.name).toBe('лети в Париж');
    b.toggleKept({ text: 'лети в Париж' });
    expect(b.saved.get().list).toEqual([]);
  });
  test('what goes on from another request is kept with its meaning and is not for a link', async () => {
    const s = await fresh();
    const ask = { text: 'а в Риме?', plan: { do: 'show' as const, places: ['Рим'], topic: 'weather' as const } };
    s.toggleKept(ask);
    expect(s.saved.get().list[0]).toMatchObject({ name: 'Рим', plan: ask.plan });
    expect(s.isKept(s.saved.get().list, { text: 'а в Риме?' })).toBe(false);
    expect(s.canShare(ask)).toBe(false);
    expect(s.canShare({ text: 'где мои филиалы', own: true })).toBe(false);
  });
  test('broken entries of the store do not take the others with them', async () => {
    box.set('jm.nano-saved', JSON.stringify([{ text: 5 }, { text: 'a', name: 'a', plan: { do: 'erase', places: [], topic: null } }, null, { text: 'лети в Рим', name: 'Рим' }]));
    expect((await fresh()).saved.get().list).toEqual([{ text: 'лети в Рим', name: 'Рим' }]);
  });
  test('no more than thirty', async () => {
    const s = await fresh();
    for (let i = 0; i < 35; i++) s.toggleKept({ text: `просьба ${i}` });
    expect(s.saved.get().list).toHaveLength(30);
  });
});

test('the text of a link is one short line of plain text', async () => {
  const { cleanText, linkOf } = await fresh();
  expect(cleanText('лети\u202e в\n\tПариж\u0000 <b>')).toBe('лети в Париж <b>');
  expect(cleanText('я'.repeat(5000))).toHaveLength(300);
  expect(cleanText(7)).toBe('');
  const { parse } = await import('../../lib/nav');
  const link = new URL(linkOf({ text: 'Сравни A&B = 100% #1; «Рим»?' }));
  expect(link.search).toBe('');
  expect(cleanText(parse(link.hash).ask)).toBe('Сравни A&B = 100% #1; «Рим»?');
});
