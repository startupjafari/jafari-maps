import { act, render } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CatalogLayer } from '../../lib/catalog';
import { cameraStore, mapState } from '../../map/controller';
import { marksStore } from './marks';
import { areaOf, PictureOnMap } from './PictureOnMap';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const COUNTRY = [46, 40, 88, 56] as const;
const raster = (o = {}) => ({ bbox: [-180, -90, 180, 90], minZoom: 0, maxZoom: 5, version: 1, times: [], versions: [], detail: { bbox: [...COUNTRY], maxZoom: 8 }, ...o });
const layer = (o = {}) => ({ id: 'marble', source: { id: 'marble' }, raster: raster(o) }) as unknown as CatalogLayer;

const setImageOverlay = vi.fn();
beforeEach(() => mapState.set({ map: { setImageOverlay } as never }));
afterEach(() => mapState.set({ map: null }));

it('a picture of the world stays one of the world wherever the map looks', () => {
  const place = (bbox: number[], zoom: number) =>
    act(() => {
      cameraStore.set({ center: [67, 48], zoom, bearing: 0, pitch: 0 });
      marksStore.set({ view: { bbox: bbox as never, zoom } });
    });
  place([60, 45, 70, 50], 7);
  const { rerender } = render(<PictureOnMap layer={layer()} opacity={1} fade={[5.5, 6.5]} />);
  expect(setImageOverlay).toHaveBeenCalledTimes(1);
  expect(setImageOverlay.mock.calls[0]![1]).toMatchObject({ bounds: [-180, -90, 180, 90], maxZoom: 5, detail: { bounds: COUNTRY, maxZoom: 8 }, fade: [5.5, 6.5], opacity: 1 });
  // A fast zoom out: another overlay would throw away all that is loaded.
  place([-100, -80, 200, 85], 1);
  // The catalogue has come anew.
  rerender(<PictureOnMap layer={layer()} opacity={1} fade={[5.5, 6.5]} />);
  expect(setImageOverlay).toHaveBeenCalledTimes(1);
});

it('a layer that is deeper everywhere has no part of its own', () => {
  expect(areaOf(raster({ bbox: [...COUNTRY], maxZoom: 8, detail: { bbox: [...COUNTRY], maxZoom: 12 } }) as never)).toEqual({ bounds: COUNTRY, maxZoom: 12, detail: null });
  expect(areaOf(raster({ detail: null }) as never)).toEqual({ bounds: [-180, -90, 180, 90], maxZoom: 5, detail: null });
});
