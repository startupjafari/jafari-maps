import type { Bounds, LngLat } from '@jafari/maps';
import type { CatalogLayer, MapShape, Mark } from '../../lib/catalog';
import { boundsOf } from '../../lib/geo';
import { go } from '../../lib/nav';
import { sawAt } from '../object/seen';
import { fly, framing, mapState } from '../../map/controller';

/** Comes closer until the group falls apart; objects in one place cannot, so at least closer. */
export function openGroup(m: Pick<Mark, 'at' | 'bounds'>) {
  const { map } = mapState.get();
  if (!map) return;
  const zoom = map.camera().zoom;
  const b = m.bounds;
  if (b && (b[2] - b[0] > 1e-5 || b[3] - b[1] > 1e-5)) {
    map.fitBounds(b, { padding: framing(56), maxZoom: 18 });
  } else fly(m.at, Math.min(19, zoom + 2.5));
}

/** Objects of the map have the card of the map, objects of a source their own. */
export function openObject(l: CatalogLayer, id: string, at?: LngLat) {
  if (at) sawAt(id, at);
  if (l.origin === 'map') go({ panel: 'object', object: id, q: '' });
  else go({ panel: 'thing', thing: { source: l.source?.id ?? l.id, id } });
}

export const openMark = (l: CatalogLayer, m: Mark) => (m.n > 1 || !m.id ? openGroup(m) : openObject(l, m.id, m.at));

export const shapePoints = (s: MapShape): LngLat[] => [...s.lines.flat(), ...s.areas.flat(2)];
export const shapeBounds = (s: MapShape): Bounds | null => boundsOf(shapePoints(s));
