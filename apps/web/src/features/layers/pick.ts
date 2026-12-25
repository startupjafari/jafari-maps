import type { Bounds, LngLat } from '@jafari/maps';
import type { CatalogLayer, MapShape, Mark } from '../../lib/catalog';
import { boundsOf, zoomFor } from '../../lib/geo';
import { go } from '../../lib/nav';
import { sawAt } from '../object/seen';
import { fly, framing, mapArea, mapState } from '../../map/controller';

/** Comes closer until the group falls apart; objects in one place cannot, so at least closer. */
export function openGroup(m: Pick<Mark, 'at' | 'bounds'>) {
  const { map } = mapState.get();
  if (!map) return;
  const { zoom, bearing } = map.camera();
  const b = m.bounds;
  if (!b || (b[2] - b[0] <= 1e-5 && b[3] - b[1] <= 1e-5)) return fly(m.at, Math.max(zoom + 1, Math.min(19, zoom + 2.5)));
  const padding = framing(56);
  const area = mapArea();
  const fits = zoomFor(b, area.width - padding.left - padding.right, area.height - padding.top - padding.bottom, bearing);
  // A wide group on a small free part would fit only from farther away.
  if (Math.min(18, fits) >= zoom + 1) map.fitBounds(b, { padding, maxZoom: 18 });
  else fly(m.at, zoom + 1);
}

/** Objects of the map have the card of the map, objects of a source their own. */
export function openObject(l: CatalogLayer, id: string, at?: LngLat) {
  if (at) sawAt(id, at);
  if (l.origin === 'map') go({ panel: 'object', object: id, q: '' });
  else go({ panel: 'thing', thing: { source: l.source?.id ?? l.id, id } });
}

/** A group with an id cannot fall apart: all of it is in one place, and the card tells of the others. */
export const openMark = (l: CatalogLayer, m: Mark) => (m.id ? openObject(l, m.id, m.at) : openGroup(m));

export const shapePoints = (s: MapShape): LngLat[] => [...s.lines.flat(), ...s.areas.flat(2)];
export const shapeBounds = (s: MapShape): Bounds | null => boundsOf(shapePoints(s));
