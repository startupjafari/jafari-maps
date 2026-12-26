import type { LngLat } from '@jafari/maps';
import type { Hit } from '../../lib/api';
import { fold } from './own-find';

/** A region is not a district: in a small town only it is left of an address. */
const REGION = /облыс|област|край$|oblast|region|province/i;
const ROADS = /road|motorway|trunk|primary|secondary|tertiary|street|unclassified/;

/** What people call it: the district and the street, or what stands there when no street is near. `null`: this is not in the town any more. */
export function nameSpot(hits: readonly Hit[], town: string, by: (name: string) => string): { name: string; at: LngLat | null } | null {
  const inside = hits.filter((h) => fold(`${h.name}, ${h.address ?? ''}`).includes(fold(town)));
  if (!inside.length) return null;
  const close = inside.filter((h) => (h.distance ?? 0) < 400);
  const house = close.find((h) => h.class === 'building' || h.class === 'house_number');
  const road = close.find((h) => ROADS.test(h.class) && h.name);
  const known = house ?? road;
  const street = known?.name ?? '';
  // "улица, район, город": what is left and is not the street itself.
  const part = (h: Hit) => (h.address ?? '').split(', ').filter((x) => x && fold(x) !== fold(town) && !street.includes(x) && !REGION.test(x)).at(-1);
  // A road has no district of its own: what stands beside it has.
  const district = (known && part(known)) || (inside.map(part).find(Boolean) ?? '');
  const beside = known ? '' : (close.find((h) => h.name)?.name ?? '');
  const name = [district, street].filter(Boolean).join(', ');
  return { name: beside ? [name, by(beside)].filter(Boolean).join(', ') : name || inside[0]!.name, at: (known ?? close[0])?.position ?? null };
}
