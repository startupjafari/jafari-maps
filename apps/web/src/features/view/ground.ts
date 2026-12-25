import type { CatalogLayer } from '../../lib/catalog';

/** Pictures of the night show lights, not the ground. */
const NIGHT = new Set(['gibs-night-lights', 'gibs-black-marble']);

/**
 * The picture the style Satellite stands on: one of the pictures from space that the server has. A finished mosaic goes before the
 * picture of a day, which has clouds; then the one that covers more, then the one that goes deeper.
 */
export function groundPicture(layers: readonly CatalogLayer[]): CatalogLayer | null {
  const area = ({ raster }: CatalogLayer) => (raster!.bbox[2] - raster!.bbox[0]) * (raster!.bbox[3] - raster!.bbox[1]);
  const [best] = layers
    .filter((l) => l.theme === 'satellite' && l.geometry === 'raster' && l.raster && !l.raster.times.length && !l.closed && !NIGHT.has(l.source?.id ?? l.id))
    .sort((a, b) => Number(b.time?.kind === 'reference') - Number(a.time?.kind === 'reference') || area(b) - area(a) || b.raster!.maxZoom - a.raster!.maxZoom);
  return best ?? null;
}
