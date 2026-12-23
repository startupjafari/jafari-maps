import { Note } from '@jafari/maps-ui';
import { useEffect } from 'react';
import { useLang, useT } from '../../i18n';
import { useDataset } from '../../lib/data';
import { useStore } from '../../lib/store';
import { followRegion, isWorld, nameIn, NEAR_ZOOM, useRegion } from '../../lib/world';
import { cameraStore } from '../../map/controller';

/** Says that only the overview is here, before somebody takes an empty map for an empty land. */
export function RegionNotice() {
  const t = useT();
  const lang = useLang();
  const world = isWorld(useDataset());
  const near = useStore(cameraStore, (c) => c.zoom >= NEAR_ZOOM);
  const region = useRegion();
  useEffect(() => (world ? followRegion(cameraStore) : undefined), [world]);
  // At sea there is nothing to miss.
  if (!world || !near || !region || region.dataset || !region.country) return null;
  return (
    <div className="notice" role="status">
      <Note>{t.world.noDetails(nameIn(region.country, lang))}</Note>
    </div>
  );
}
