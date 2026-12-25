import type { LngLat } from '@jafari/maps';
import type { Hit } from '../../lib/api';
import { distance } from '../../lib/geo';

/** Where to ask the map for a city. The name, the place and whether it exists at all are those of the answer. */
export const CITIES: readonly { name: string; position: LngLat }[] = [
  { name: 'Астана', position: [71.43, 51.13] },
  { name: 'Алматы', position: [76.95, 43.24] },
  { name: 'Шымкент', position: [69.59, 42.32] },
  { name: 'Актау', position: [51.17, 43.65] },
];
/** The centre of a city is not everywhere the same point, m. */
const NEAR = 25_000;

export function cityOf(asked: { position: LngLat }, hits: readonly Hit[]): { name: string; position: LngLat } | null {
  const h = hits.find((x) => x.class === 'city' && distance(x.position, asked.position) < NEAR);
  return h ? { name: h.name, position: h.position } : null;
}
