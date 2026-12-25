import { describe, expect, it, vi } from 'vitest';
import { atmosphereDict } from '../../i18n/atmosphere';
import { dayPicture, nightPicture } from './store';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

describe('the pictures of the globe', () => {
  const layer = (id: string, o = {}) => ({ id, source: { id }, raster: {}, closed: null, ...o }) as never;
  it('are those two and only when the server has them', () => {
    const list = [layer('gibs-night-lights'), layer('gibs-black-marble'), layer('gibs-true-color'), layer('gibs-blue-marble')];
    expect(dayPicture(list)?.id).toBe('gibs-blue-marble');
    expect(nightPicture(list)?.id).toBe('gibs-black-marble');
    for (const none of [undefined, [], [layer('gibs-black-marble', { raster: null })], [layer('gibs-black-marble', { closed: {} })]]) expect(nightPicture(none)).toBeNull();
  });
});

it('names the stars in three languages', () => {
  const { ru, kk, en } = atmosphereDict;
  for (const k of ['starsFrom', 'starsText'] as const) {
    expect(new Set([ru[k], kk[k], en[k]]).size).toBe(3);
    expect(en[k]).toMatch(/^[^а-яё]+$/i);
  }
});
