import { afterEach, expect, it, vi } from 'vitest';
import { isPartial, search } from './api';

afterEach(() => vi.unstubAllGlobals());

it('searches on both sides of the 180th meridian', async () => {
  const hit = (id: string, score: number) => ({ id, class: 'cafe', name: id, address: null, position: [179, -17], bbox: null, distance: null, score });
  const asked: string[] = [];
  vi.stubGlobal('fetch', async (url: string) => {
    const box = new URLSearchParams(url.split('?')[1]).get('bbox')!;
    asked.push(box);
    const west = box.startsWith('178');
    return new Response(JSON.stringify(west ? { hits: [hit('a', 0.9), hit('b', 0.5)] } : { hits: [hit('c', 0.7), hit('b', 0.5)], partial: true }));
  });
  const p = { q: 'cafe', lang: 'en', dataset: 'world', limit: 10 } as const;
  const hits = await search({ ...p, bbox: [178, -19, 182, -15] });
  expect(asked).toEqual(['178.00000,-19.00000,180.00000,-15.00000', '-180.00000,-19.00000,-178.00000,-15.00000']);
  expect(hits.map((h) => h.id)).toEqual(['a', 'c', 'b']);
  expect(isPartial(hits)).toBe(true);
});
