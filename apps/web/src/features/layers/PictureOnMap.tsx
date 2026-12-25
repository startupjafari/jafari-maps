import type { ImageOverlay } from '@jafari/maps';
import { useEffect } from 'react';
import { type CatalogLayer, imageUrl, type LayerRaster } from '../../lib/catalog';
import { useMap } from '../../map/controller';
import { useDay, usePair } from '../satellite/store';
import { useMarks } from './marks';

/** A part of the picture is there closer than the rest: outside it has nothing at those zooms. */
export function useSpot(r: LayerRaster | null | undefined) {
  const closer = useMarks((s) => {
    const v = s.view?.bbox;
    const b = r?.detail?.bbox;
    return !!v && !!b && v[0] >= b[0] && v[1] >= b[1] && v[2] <= b[2] && v[3] <= b[3];
  });
  const part = closer ? r?.detail : null;
  // The catalogue comes anew every minute with the same numbers.
  const key = (part?.bbox ?? r?.bbox ?? []).join();
  const known = SPOTS.get(key) ?? part?.bbox ?? r?.bbox ?? [0, 0, 0, 0];
  SPOTS.set(key, known);
  return { bounds: known, maxZoom: part?.maxZoom ?? r?.maxZoom ?? 0 };
}
const SPOTS = new Map<string, LayerRaster['bbox']>();

interface Props {
  layer: CatalogLayer;
  opacity: number;
  order?: number;
  id?: string;
  /** `night`: only where the Sun is down. */
  light?: 'always' | 'night';
  /** Of the divider «before and after». */
  side?: ImageOverlay['side'];
  /** Instead of the chosen day. */
  of?: string;
}

/** A picture that is on as a layer; while two are compared it is the right one. */
export function LayerPicture(p: Pick<Props, 'layer' | 'opacity'>) {
  const pair = usePair();
  return <PictureOnMap {...p} side={pair?.right.layer.id === p.layer.id ? 'right' : 'both'} />;
}

/** A picture of a source, of the chosen day if there are several. */
export function PictureOnMap({ layer, opacity, id = `cat/${layer.id}`, order = 0, light = 'always', side = 'both', of }: Props) {
  const map = useMap();
  const r = layer.raster;
  const day = useDay(layer)?.version;
  const version = of ?? day ?? r?.version;
  const { bounds, maxZoom } = useSpot(r);
  useEffect(() => {
    if (r) map?.setImageOverlay(id, { url: imageUrl(layer, null, version), minZoom: r.minZoom, maxZoom, bounds, opacity, order, light, side });
    // Another version has other addresses.
  }, [map, id, version, bounds, maxZoom, opacity, order, light, side]);
  useEffect(() => () => map?.setImageOverlay(id, null), [map, id]);
  return null;
}
