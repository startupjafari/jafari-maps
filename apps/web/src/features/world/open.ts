import type { DatasetInfo } from '@jafari/maps';
import { datasets } from '../../lib/data';
import { go } from '../../lib/nav';
import { frameOf, isWorld, world } from '../../lib/world';
import { framing, mapState } from '../../map/controller';

/** Leaves the admin pages for a dataset: a country of the world is a place on the open map, not another map. */
export function openDataset(d: DatasetInfo) {
  const country = isWorld(datasets.get().current) && world.get().info?.members.find((m) => m.id === d.id);
  if (!country) {
    datasets.set({ current: d, home: null });
    return go({ admin: null, dataset: d.id, camera: null });
  }
  go({ admin: null });
  mapState.get().map?.fitBounds(frameOf(country), { padding: framing(32) });
}
