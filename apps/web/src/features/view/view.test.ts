import { readFileSync } from 'node:fs';
import { STYLES } from '@jafari/maps';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { viewDict } from '../../i18n/view';
import { readCatalog } from '../../lib/catalog';
import { MAP_STYLES } from '../../lib/nav';
import { restore, STYLE_FACTS } from '../../lib/settings';
import { groundPictures } from './ground';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

describe('styles', () => {
  it('are the same as in the SDK', () => {
    expect(STYLE_FACTS).toEqual(STYLES);
    expect([...MAP_STYLES].sort()).toEqual(Object.keys(STYLES).sort());
  });
  it('have the theme of the page before the first paint as well', () => {
    const script = readFileSync('public/theme.js', 'utf8');
    for (const s of MAP_STYLES) {
      history.replaceState(null, '', `#at=1,2,3&st=${s}&p=view`);
      new Function('matchMedia', script)(() => ({ matches: false }));
      expect(document.documentElement.dataset.theme, s).toBe(STYLE_FACTS[s].theme);
    }
    history.replaceState(null, '', location.pathname);
  });
  it('have their words in three languages', () => {
    const flat = (o: object): [string, string][] => Object.entries(o).flatMap(([k, v]) => (typeof v === 'object' ? flat(v as object).map(([a, b]): [string, string] => [`${k}.${a}`, b]) : [[k, typeof v === 'function' ? v(8) : v]]));
    const keys = flat(viewDict.ru).map(([k]) => k);
    for (const d of [viewDict.kk, viewDict.en]) expect(flat(d).map(([k]) => k)).toEqual(keys);
    for (const [k, v] of flat(viewDict.en)) expect(v, k).toMatch(/^[^а-яё]+$/i);
    for (const [k, v] of flat(viewDict.kk)) expect(v, k).not.toBe(Object.fromEntries(flat(viewDict.ru))[k]);
  });
});

describe('settings', () => {
  const kept = (v: object) => (localStorage.setItem('jm.settings', JSON.stringify(v)), restore());
  beforeEach(() => localStorage.clear());
  it('of the time before the styles keep their theme', () => {
    expect(kept({ theme: 'dark' }).style).toBe('midnight');
    expect(kept({ theme: 'light' }).style).toBe('light');
    expect(kept({}).style).toBe('system');
  });
  it('follow a theme that an older version has changed since', () => {
    expect(kept({ theme: 'dark', style: 'tactical' })).toMatchObject({ theme: 'dark', style: 'tactical' });
    expect(kept({ theme: 'light', style: 'tactical' }).style).toBe('light');
    expect(kept({ theme: 'system', style: 'tactical' }).style).toBe('system');
  });
  it('drop what is no style', () => {
    expect(kept({ theme: 'dark', style: 'noir' })).toMatchObject({ style: 'midnight' });
  });
});

describe('the picture below the map', () => {
  const raster = (o = {}) => ({ version: 1, min_zoom: 0, max_zoom: 4, bbox: [-180, -85, 180, 85], ...o });
  const layer = (id: string, o = {}) => ({ id, theme: 'satellite', geometry: 'raster', source: { id }, time: { kind: 'observation' }, raster: raster(), ...o });
  const pick = (...layers: object[]) => groundPictures(readCatalog({ layers }).layers).map((l) => l.id);
  it('is a mosaic before the picture of a day, and the world before a part of it', () => {
    expect(pick(layer('day'), layer('mosaic', { time: { kind: 'reference' } }))).toEqual(['mosaic']);
    expect(pick(layer('city', { raster: raster({ bbox: [76, 43, 77, 44], max_zoom: 14 }) }), layer('day'))).toEqual(['day']);
  });
  it('is neither lights of the night, nor another map, nor a layer without data', () => {
    expect(pick(layer('gibs-night-lights'), layer('snow', { theme: 'snow' }), layer('empty', { raster: null }), layer('closed', { readiness: 'needs_agreement' }))).toEqual([]);
  });
  it('is not the archive that is deep at some places only', () => {
    const bbox = [-180, -85, 180, 85];
    const mosaic = (id: string, observed: string, o: object) => layer(id, { time: { kind: 'reference', observed: `${observed}T00:00:00Z` }, raster: raster(o) });
    const archive = mosaic('archive', '2000-12-01', { bbox, places: true, detail: { bbox, max_zoom: 12 } });
    const marble = mosaic('marble', '2004-08-01', { bbox, max_zoom: 5, detail: { bbox: [46, 40, 88, 56], max_zoom: 8 } });
    const land = mosaic('land', '2021-01-01', { bbox: [-180, -60, 180, 83], max_zoom: 10 });
    const country = mosaic('country', '2021-01-01', { bbox: [46, 40, 88, 56], max_zoom: 11 });
    expect(pick(archive, country, marble, land)).toEqual(['marble', 'land', 'country']);
  });
  it('is sharper where a mosaic of a part of the world is, unless that is an old one', () => {
    const mosaic = (id: string, observed: string, max_zoom: number, o = {}) => layer(id, { time: { kind: 'reference', observed: `${observed}T00:00:00Z` }, raster: raster({ max_zoom, ...o }) });
    const bbox = [46, 40, 88, 56];
    const world = mosaic('world', '2004-08-01', 5, { detail: { bbox, max_zoom: 8 } });
    const country = mosaic('country', '2021-01-01', 11, { bbox });
    const archive = mosaic('archive', '2000-12-01', 8, { bbox, detail: { bbox, max_zoom: 12 } });
    expect(pick(country, archive, layer('day'), world)).toEqual(['world', 'country']);
    expect(pick(archive, world)).toEqual(['world']);
    const land = (zoom: number) => mosaic('land', '2021-01-01', zoom, { bbox: [-180, -60, 180, 83] });
    expect(pick(country, land(10), world)).toEqual(['world', 'land', 'country']);
    // The country has nothing to add then.
    expect(pick(country, land(11), world)).toEqual(['world', 'land']);
    expect(pick(country, layer('day'))).toEqual(['day', 'country']);
    expect(pick(country)).toEqual(['country']);
  });
});
