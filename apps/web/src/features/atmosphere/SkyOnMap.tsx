import { useEffect } from 'react';
import type { CatalogLayer } from '../../lib/catalog';
import { useSettings } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { cameraStore, mapState, useMap } from '../../map/controller';
import { PictureOnMap } from '../layers/PictureOnMap';
import { followCatalog } from '../layers/store';
import { shown, spinning, useGlobePictures, useSun } from './store';

function OfGlobe({ layer, id, order, night }: { layer: CatalogLayer; id: string; order: number; night?: boolean }) {
  const opacity = useStore(cameraStore, (c) => shown(c.zoom));
  return opacity ? <PictureOnMap layer={layer} opacity={opacity} id={id} order={order} light={night ? 'night' : 'always'} /> : null;
}

/** Air, stars, the Sun and the pictures of the globe, as the settings and the address have them. */
export default function SkyOnMap() {
  const map = useMap();
  const { haze, stars, shadows } = useSettings((s) => s.atmosphere);
  const { choice, time } = useSun();
  const { day, night, wanted } = useGlobePictures();
  useEffect(() => map?.setAtmosphere({ haze, stars, shadows, sun: choice === 'at' ? new Date(time!) : choice }), [map, haze, stars, shadows, choice, time]);
  useEffect(() => (wanted ? followCatalog() : undefined), [wanted]);
  // A hand on the map ends the turning, and so does a new projection.
  useEffect(() => {
    if (!map) return;
    const look = () => spinning.set({ on: map.spin() !== 0 });
    look();
    const off = [map.on('moveend', look), mapState.subscribe(look)];
    return () => off.forEach((f) => f());
  }, [map]);
  return (
    <>
      {day && <OfGlobe layer={day} id="sky/day" order={-99} />}
      {night && <OfGlobe layer={night} id="sky/night" order={-98} night />}
    </>
  );
}
