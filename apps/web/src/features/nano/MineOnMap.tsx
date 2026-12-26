import type { FillOverlay, LineOverlay, LngLat, PointsOverlay } from '@jafari/maps';
import { useMemo } from 'react';
import { useOverlay } from '../../map/controller';
import type { Happening } from '../command/model';
import type { Hazard, Storm } from './mine-events';
import { galeRing } from './mine-geo';

export interface Marked {
  /** Of the user: a ring around each that is affected. `own`: the point itself is drawn by the table. */
  objects: { at: LngLat; danger: boolean; own: boolean }[];
  events: { of: Hazard; event: Happening }[];
  storms: readonly Storm[];
  /** From an object to what is near it. */
  links: [LngLat, LngLat][];
}
const [RED, AMBER, BLUE, STORM] = ['#e5484d', '#f2a33a', '#2563eb', '#7048e8'];
export const SIGNS: Record<Hazard, readonly [string, string]> = { quakes: ['quake', '#c2410c'], fires: ['fire', '#dc2626'], storms: ['cyclone', STORM], volcanoes: ['volcano', '#9f1239'], air: ['sensor', '#64748b'] };
/** More lines than this are a web, not an answer. */
const LINKS = 150;

/** How it was counted, under the rows; and on the map what an answer about places of the user shows: who is affected, by what, and how far a storm reaches. Is there as long as the answer is. */
export default function MineOnMap({ marked, more }: { marked: Marked; more: string }) {
  const { halo, points, events, links, gale, cones } = useMemo(() => {
    const at = marked.objects.map((o) => o.at);
    const colors = marked.objects.map((o) => (o.danger ? RED : AMBER));
    const saved = marked.objects.filter((o) => !o.own).map((o) => o.at);
    const seen = new Map(marked.events.map((x) => [x.event.id, x]));
    const list = [...seen.values()];
    const rings = marked.storms.flatMap((s) => (s.gale ? [[galeRing(s.gale, s.event.position)]] : []));
    const areas = marked.storms.flatMap((s) => s.cone ?? []);
    return {
      halo: at.length ? ({ type: 'points', coordinates: at, colors, color: AMBER, width: 40, opacity: 0.35, order: 20 } satisfies PointsOverlay) : null,
      points: saved.length ? ({ type: 'points', coordinates: saved, color: BLUE, width: 16, outline: { color: '#ffffff', width: 2 }, order: 22 } satisfies PointsOverlay) : null,
      events: list.length ? ({ type: 'points', coordinates: list.map((x) => x.event.position), icons: list.map((x) => SIGNS[x.of][0]), colors: list.map((x) => SIGNS[x.of][1]), color: RED, width: 26, outline: { color: '#ffffff', width: 2 }, cluster: { radius: 30, minPoints: 4 }, order: 19 } satisfies PointsOverlay) : null,
      links: marked.links.length && marked.links.length <= LINKS ? ({ type: 'line', coordinates: marked.links, color: '#ffffff', opacity: 0.85, width: 2, outline: { color: '#0b1730', width: 1 }, order: 18 } satisfies LineOverlay) : null,
      gale: rings.length ? ({ type: 'fill', coordinates: rings, color: RED, opacity: 0.22, outline: { color: RED, width: 2 }, order: 12 } satisfies FillOverlay) : null,
      cones: areas.length ? ({ type: 'fill', coordinates: areas, color: STORM, opacity: 0.16, outline: { color: STORM, width: 2 }, order: 11 } satisfies FillOverlay) : null,
    };
  }, [marked]);
  useOverlay('nano-mine-halo', halo);
  useOverlay('nano-mine-points', points);
  useOverlay('nano-mine-events', events);
  useOverlay('nano-mine-links', links);
  useOverlay('nano-mine-gale', gale);
  useOverlay('nano-mine-cones', cones);
  return <p className="mine-more">{more}</p>;
}
