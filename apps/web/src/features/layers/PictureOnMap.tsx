import type { ImageOverlay } from '@jafari/maps';
import { useEffect } from 'react';
import { type CatalogLayer, imageUrl, type LayerRaster } from '../../lib/catalog';
import { useMap } from '../../map/controller';
import { useDay, usePair } from '../satellite/store';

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
  /** Of the divider «before and after». */
  side?: ImageOverlay['side'];
  /** Zooms of the map: not there at the first, whole at the second. */
  fade?: ImageOverlay['fade'];
  /** Instead of the chosen day. */
  of?: string;
}

/** A picture that is on as a layer; while two are compared it is the right one. */
export function LayerPicture(p: Pick<Props, 'layer' | 'opacity'>) {
  const pair = usePair();
  return <PictureOnMap {...p} side={pair?.right.layer.id === p.layer.id ? 'right' : 'both'} />;
}

/** A picture of a source, of the chosen day if there are several. */
export function PictureOnMap({ layer, opacity, id = `cat/${layer.id}`, order = 0, light = 'always', side = 'both', fade = null, of }: Props) {
  const map = useMap();
  const r = layer.raster;
  const day = useDay(layer)?.version;
  const version = of ?? day ?? r?.version;
  const area = areaOf(r);
  useEffect(() => {
    if (r) map?.setImageOverlay(id, { url: imageUrl(layer, null, version), minZoom: r.minZoom, ...area, opacity, order, light, side, fade });
    // Another version has other addresses.
  }, [map, id, version, area, opacity, order, light, side, fade?.[0], fade?.[1]]);
  useEffect(() => () => map?.setImageOverlay(id, null), [map, id]);
  return null;
}
