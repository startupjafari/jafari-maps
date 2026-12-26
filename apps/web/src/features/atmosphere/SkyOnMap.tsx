import { useEffect } from 'react';
import type { CatalogLayer } from '../../lib/catalog';
import { useMap } from '../../map/controller';
import { PictureOnMap } from '../layers/PictureOnMap';
import { useNav } from '../../lib/nav';
import { isEmpty } from '../analytics/store';
import { followCatalog, isOn, useCatalog } from '../layers/store';
import { useForecasts } from '../weather/store';
import { useStore } from '../../lib/store';
import { daylight, FADE, useGlobePictures } from './store';

function OfGlobe({ layer, id, order, night }: { layer: CatalogLayer; id: string; order: number; night?: boolean }) {
  return <PictureOnMap layer={layer} opacity={1} fade={FADE} id={id} order={order} light={night ? 'night' : 'always'} />;
}

/** Colours that mean numbers are on the map: the night would make another number of each, and a picture under them another colour. */
function useColoured() {
  const forecast = useForecasts().length > 0;
  const layers = useCatalog((s) => s.catalog?.layers);
  return useNav((n) => forecast || (n.hexes !== null && !isEmpty(n.hexes)) || !!layers?.some((l) => l.statistics && isOn(l, n.layers)));
}

/** The Earth as it is now: day and night by the clock or as asked for, air, stars, shadows of buildings, the pictures the server has. There is nothing to
 *  choose; the engine leaves out what the quality `performance` does not have. */
export default function SkyOnMap() {
  const map = useMap();
  const plain = useColoured();
  const { day, night } = useGlobePictures();
  const at = useStore(daylight, (s) => s.at);
  useEffect(() => map?.setAtmosphere({ haze: true, stars: true, shadows: true, sun: plain ? 'off' : (at ?? 'now') }), [map, plain, at]);
  useEffect(followCatalog, []);
  return (
    <>
      {day && !plain && <OfGlobe layer={day} id="sky/day" order={-99} />}
      {night && !plain && <OfGlobe layer={night} id="sky/night" order={-98} night />}
    </>
  );
}
