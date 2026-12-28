import type { ImageOverlay } from '@jafari/maps';
import { useEffect } from 'react';
import { type CatalogLayer, imageUrl, type LayerRaster } from '../../lib/catalog';
import { useMap } from '../../map/controller';

/** The bounds of the tiles and the part that goes deeper, for `setImageOverlay`: the same objects while the numbers are the same. */
export function areaOf(r: LayerRaster | null | undefined): Pick<ImageOverlay, 'bounds' | 'maxZoom' | 'detail'> {
  // The catalogue comes anew every minute with the same numbers.
  const key = JSON.stringify([r?.bbox, r?.maxZoom, r?.detail]);
  let area = AREAS.get(key);
  if (!area) {
    const d = r?.detail;
    // All of the layer goes deeper: a hole there is a hole, not a place for something coarser.
    const all = !!r && !!d && d.bbox.every((v, i) => v === r.bbox[i]);
    area = { bounds: r?.bbox ?? [0, 0, 0, 0], maxZoom: (all ? d?.maxZoom : r?.maxZoom) ?? 0, detail: d && !all ? { bounds: d.bbox, maxZoom: d.maxZoom } : null };
    AREAS.set(key, area);
  }
  return area;
}
const AREAS = new Map<string, ReturnType<typeof areaOf>>();

interface Props {
  layer: CatalogLayer;
  opacity: number;
  order?: number;
  id?: string;
  /** `night`: only where the Sun is down. */
  light?: 'always' | 'night';
  /** Zooms of the map: not there at the first, whole at the second. */
  fade?: ImageOverlay['fade'];
  /** Instead of that day. */
  of?: string;
}

/** A picture of a source: of what is just ahead, or of the day the server shows by itself if there are several. */
export function PictureOnMap({ layer, opacity, id = `cat/${layer.id}`, order = 0, light = 'always', fade = null, of }: Props) {
  const map = useMap();
  const r = layer.raster;
  const day = r?.versions.find((v) => v.current)?.version;
  const version = of ?? day ?? r?.version;
  const area = areaOf(r);
  const at = r?.now ? r.times[0]!.at : null;
  useEffect(() => {
    if (r) map?.setImageOverlay(id, { url: imageUrl(layer, at, version), minZoom: r.minZoom, ...area, opacity, order, light, fade, poles: r.poles });
    // Another version has other addresses.
  }, [map, id, version, at, area, opacity, order, light, fade?.[0], fade?.[1]]);
  useEffect(() => () => map?.setImageOverlay(id, null), [map, id]);
  return null;
}
