import type { Bounds } from '@jafari/maps';
import { bodyOf, datasets } from '../../lib/data';
import { nav } from '../../lib/nav';
import { goTo, zoomOn } from './body';
import { distance } from './geo';
import { bodyInfo } from './world';

/** What lies in a box, whole, on the body that is on the screen. */
export async function fitBox([w, s, e, n]: Bounds) {
  const id = nav.get().body;
  const dataset = datasets.get().bodies.find((d) => bodyOf(d) === id);
  if (!id || !dataset) return;
  const { radius } = (await bodyInfo(id, dataset.version)).body;
  const [x, y] = [(w + e) / 2, (s + n) / 2];
  const wide = Math.max(distance([w, y], [x, y], radius), distance([e, y], [x, y], radius), distance([x, s], [x, n], radius) / 2);
  goTo([((((x + 180) % 360) + 360) % 360) - 180, y], zoomOn(Math.max(2 * wide, 200), radius), radius);
}
