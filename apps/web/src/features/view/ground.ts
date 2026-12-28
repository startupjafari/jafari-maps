import type { CatalogLayer } from '../../lib/catalog';

/** Pictures of the night show lights, not the ground. */
const NIGHT = new Set(['gibs-night-lights', 'gibs-black-marble']);

const area = ({ raster }: CatalogLayer) => (raster!.bbox[2] - raster!.bbox[0]) * (raster!.bbox[3] - raster!.bbox[1]);
/** Of what is photographed place by place only the overview is there everywhere. */
const depth = ({ raster }: CatalogLayer) => (raster!.places ? raster!.maxZoom : Math.max(raster!.maxZoom, raster!.detail?.maxZoom ?? 0));
const finished = (l: CatalogLayer) => l.time?.kind === 'reference';
const taken = (l: CatalogLayer) => l.time?.observed ?? 0;

/**
 * What the style Satellite stands on: pictures from space that the server has, the lowest first. A finished mosaic goes before the
 * picture of a day, which has clouds; then the one that covers more, then the one that goes deeper. Mosaics that are sharper and not
 * older lie on it, each on those that cover more, and show them wherever they have nothing themselves.
 */
export function groundPictures(layers: readonly CatalogLayer[]): CatalogLayer[] {
  const all = layers
    .filter((l) => l.theme === 'satellite' && l.geometry === 'raster' && l.raster && !l.raster.times.length && !l.closed && !NIGHT.has(l.source?.id ?? l.id))
    .sort((a, b) => Number(finished(b)) - Number(finished(a)) || area(b) - area(a) || depth(b) - depth(a));
  const best = all[0];
  if (!best) return [];
  const sharper = all
    .filter((l) => finished(l) && taken(l) >= taken(best))
    .sort((a, b) => area(b) - area(a) || depth(b) - depth(a))
    .reduce((kept, l) => (depth(l) > depth(kept[kept.length - 1]!) ? [...kept, l] : kept), [best]);
  if (sharper.length > 1) return sharper;
  // The only mosaic is of a part: around it there is at least the picture of a day.
  const [wider] = all.filter((l) => area(l) > area(best)).sort((a, b) => area(b) - area(a));
  return wider ? [wider, best] : [best];
}
