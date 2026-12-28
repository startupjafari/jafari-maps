import type { BodyObject, Landing } from './api';
import { distance } from './geo';

/** Of rounding, not of finding: the tiles and the search hold the same places as the list, a little coarser. Metres. */
const SAME = 1000;
const bare = (s: string) => s.toLowerCase().replace(/[«»"'“”]/g, '').trim();
/** The record of a place of the map: by the id the map gives, or else by the name and the place together. Two craft may lie side by side. */
export function landingOf(o: Pick<BodyObject, 'names' | 'position' | 'missions'>, all: readonly Landing[], radius: number): Landing | null {
  const known = all.find((l) => o.missions.some((m) => m.id === l.id));
  if (known) return known;
  const names = new Set(Object.values(o.names).map((n) => bare(n ?? '')));
  const near = all.map((l) => ({ l, d: distance(o.position, l.position, radius) })).filter(({ d }) => d < SAME).sort((a, b) => a.d - b.d);
  return near.find(({ l }) => Object.values(l.names).some((n) => n && names.has(bare(n))))?.l ?? null;
}
