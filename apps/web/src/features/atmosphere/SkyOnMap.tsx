import { useEffect } from 'react';
import type { CatalogLayer } from '../../lib/catalog';
import { useMap } from '../../map/controller';
import { PictureOnMap } from '../layers/PictureOnMap';
import { followCatalog } from '../layers/store';
import { FADE, useGlobePictures } from './store';

function OfGlobe({ layer, id, order, night }: { layer: CatalogLayer; id: string; order: number; night?: boolean }) {
  return <PictureOnMap layer={layer} opacity={1} fade={FADE} id={id} order={order} light={night ? 'night' : 'always'} />;
}

/** The Earth as it is now: day and night by the clock, air, stars, shadows of buildings, the pictures the server has. There is nothing to
 *  choose; the engine leaves out what the quality `performance` does not have. */
export default function SkyOnMap() {
  const map = useMap();
  const { day, night } = useGlobePictures();
  useEffect(() => map?.setAtmosphere({ haze: true, stars: true, shadows: true, sun: 'now' }), [map]);
  useEffect(followCatalog, []);
  return (
    <>
      {day && <OfGlobe layer={day} id="sky/day" order={-99} />}
      {night && <OfGlobe layer={night} id="sky/night" order={-98} night />}
    </>
  );
}
