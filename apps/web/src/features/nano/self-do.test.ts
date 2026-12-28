import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import type { CatalogLayer } from '../../lib/catalog';
import { equals, flyingIn, layersNamed } from './self-layers';
import { boxOf, tilesOf } from './self-offline';
import { READERS } from './show';

vi.hoisted(() => {
  globalThis.matchMedia = ((media: string) => ({ matches: false, media, addEventListener() {}, removeEventListener() {} })) as unknown as typeof matchMedia;
});
const layer = (id: string, en: string, ru: string, kk: string, categories: [string, string, string, string][] = []) =>
  ({ id, origin: 'map', geometry: 'point', names: { en, ru, kk }, categories: categories.map(([i, e, r, k]) => ({ id: i, names: { en: e, ru: r, kk: k } })), count: 5, closed: null }) as unknown as CatalogLayer;
const all = [
  layer('airports', 'Airports', 'Аэропорты', 'Әуежайлар'),
  layer('usgs', 'Earthquakes', 'Землетрясения', 'Жер сілкінісі'),
  layer('osm-education', 'Education', 'Образование', 'Білім беру', [['school', 'Schools', 'Школы', 'Мектептер'], ['university', 'Universities', 'Университеты', 'Университеттер']]),
  layer('power', 'Power plants', 'Электростанции', 'Электр станциялары'),
  layer('power-planned', 'Planned power plants', 'Строящиеся электростанции', 'Салынып жатқан электр станциялары'),
];
const named = (what: string) => {
  const f = layersNamed(what, all, 'en', () => []);
  return equals(f).map((x) => x.layer.id + (x.kind ? `:${x.kind}` : ''));
};
describe('a layer by its name in the catalogue', () => {
  it.each([
    ['аэропорты', ['airports']],
    ['слой аэропортов', ['airports']],
    ['әуежайлар', ['airports']],
    ['airport', ['airports']],
    ['землетрясения', ['usgs']],
    ['школы', ['osm-education:school']],
    ['мектептер', ['osm-education:school']],
    ['electric things', []],
    ['электростанции', ['power']],
    ['строящиеся электростанции', ['power-planned']],
    ['драконы', []],
    ['порталы', []],
  ])('%s', (what, want) => expect(named(what)).toEqual(want));
  it('knows what flies and sails', () => {
    expect([flyingIn('самолёты'), flyingIn('жерсеріктер'), flyingIn('ships'), flyingIn('спутниковый снимок')]).toEqual(['aircraft', 'satellites', 'ships', null]);
  });
});

describe('tiles of an area', () => {
  it('cover it, once each', () => {
    const list = tilesOf(boxOf([76.93, 43.24], 15), 14);
    expect(new Set(list.map(String)).size).toBe(list.length);
    expect(list.filter(([z]) => z === 0)).toEqual([[0, 0, 0]]);
    expect(list.map(String)).toContain(`14,${Math.floor(((76.93 + 180) / 360) * 2 ** 14)},6003`);
    expect(list.length).toBeLessThan(900);
  });
  it('go over the 180th meridian', () => {
    const x = new Set(tilesOf(boxOf([179.99, -17], 15), 10).filter(([z]) => z === 10).map(([, c]) => c));
    expect(x.has(0) && x.has(1023)).toBe(true);
  });
});

describe('time of reading', () => {
  const phrases = ['requests', 'practice', 'exam'].flatMap((n) => {
    try {
      return [...readFileSync(`src/features/nano/${n}.json`, 'utf8').matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((m) => m[1]!).filter((x) => x.length > 5);
    } catch {
      return [];
    }
  });
  it('is not seen by the user', () => {
    expect(phrases.length).toBeGreaterThan(100);
    const read = (p: string) => {
      const start = performance.now();
      for (const r of READERS) r(p, 'ru', null);
      return performance.now() - start;
    };
    // The very first ones are read by code that is not compiled yet.
    phrases.slice(0, 50).forEach(read);
    // One frame of a screen for all the readers together. The best of many: it may wait for the garbage collector, or for other programs on a busy computer.
    const slow = (p: string) => Array.from({ length: 20 }).every(() => read(p) > 16);
    expect(phrases.filter(slow)).toEqual([]);
  }, 30_000);
});
