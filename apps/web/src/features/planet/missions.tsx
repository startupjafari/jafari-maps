import type { LngLat, Overlay } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import { useLang } from '../../i18n';
import { type Loaded, useLoad } from '../../lib/data';
import { useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { type PinSpec, useMap, useMapColors, useOverlay, usePins } from '../../map/controller';
import { getMissions, type Missions, type Orbit, say } from './api';
import { useBody, useWords } from './body';
import { craftAt, since, until } from './ephemeris';
import { curved } from './geo';
import { kindIcon } from './kinds';
import { useMoment } from './moment';

/** Which one the list has open, and whose ways around the body are drawn. */
export const chosen = createStore<{ id: string | null; orbits: readonly string[] }>({ id: null, orbits: [] });

/** Asked for when the sheet opens: the names of the landings are on the map without it. */
export function useMissions(on = true): Loaded<Missions> {
  const { id, dataset, missions } = useBody();
  return useLoad(on && missions ? `${id} ${dataset.version}` : null, (s) => kept(id, dataset.version, s));
}
let memory: { key: string; data: Missions } | null = null;
async function kept(id: string, version: string, signal: AbortSignal): Promise<Missions> {
  const key = `${id} ${version}`;
  if (memory?.key !== key) memory = { key, data: await getMissions(id, signal) };
  return memory.data;
}

/** One revolution takes about this long, ms: half of it before the moment and half after. */
const TURN = 2 * 3_600_000;
export function orbitLine(o: Orbit, at: number, radius: number): { line: LngLat[]; now: LngLat } | null {
  const now = craftAt(o.way, at, radius);
  if (!now) return null;
  const [a, b] = [Math.max(since(o.way), at - TURN / 2), Math.min(until(o.way), at + TURN / 2)];
  const line = Array.from({ length: 121 }, (_, i) => craftAt(o.way, a + ((b - a) * i) / 120, radius)?.position).filter((p): p is LngLat => !!p);
  return { line, now: now.position };
}

export function MissionsOnBody() {
  const lang = useLang();
  const c = useWords();
  const colors = useMapColors();
  const open = useNav((n) => n.panel === 'missions');
  const { data } = useMissions(open);
  const { id, orbits } = useStore(chosen, (s) => s);
  const { sky, radius } = useBody();
  const at = useMoment();
  const pins = useMemo(
    (): PinSpec[] =>
      open && data
        ? data.landings.map((l) => ({
            key: `l/${l.id}`,
            position: l.position,
            kind: l.id === id ? 'pin' : 'dot',
            label: say(l.names, lang, l.id),
            icon: l.id === id ? kindIcon('landing_site') : undefined,
            onClick: () => chosen.set({ id: l.id }),
          }))
        : [],
    [open, data, id, lang],
  );
  const flying = useMemo(() => (sky.data?.orbits ?? []).filter((o) => orbits.includes(o.id)).flatMap((o) => ({ o, way: orbitLine(o, at, radius) })), [sky.data, orbits, at, radius]);
  usePins([...pins, ...flying.flatMap(({ o, way }): PinSpec[] => (way ? [{ key: `o/${o.id}`, position: way.now, kind: 'track', label: `${say(o.names, lang, o.id)}: ${c.missions.above}` }] : []))]);
  // Every landing is a point to press here: the signs that the map has for some of them would lie under the points.
  const map = useMap();
  const points = open && !!data;
  useEffect(() => {
    if (!map || !points) return;
    map.setClassOpacity(['landing_site'], 0);
    return () => map.setClassOpacity(['landing_site'], 1);
  }, [map, points]);
  useOverlay(
    'body/tracks',
    useMemo((): Overlay | null => (open && data?.tracks.length ? { type: 'line', coordinates: data.tracks.flatMap((x) => x.lines), color: colors.route, width: 3, order: 20, outline: { color: colors.casing, width: 1.5 } } : null), [open, data, colors]),
  );
  useOverlay(
    'body/orbits',
    useMemo((): Overlay | null => {
      const lines = flying.flatMap(({ way }) => (way && way.line.length > 1 ? [curved(way.line)] : []));
      return lines.length ? { type: 'line', coordinates: lines, color: colors.measure, width: 2, order: 21, outline: { color: colors.casing, width: 1 } } : null;
    }, [flying, colors]),
  );
  return null;
}
