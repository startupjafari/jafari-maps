import type { JafariMap, Language, LngLat, Overlay } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import { useLang } from '../../i18n';
import { type Loaded, useLoad } from '../../lib/data';
import { useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { type PinSpec, useMap, useMapColors, useOverlay, usePins } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { getMissions, type Landing, type Missions, type Orbit, say } from './api';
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

const SITES = 'body/landings';
let onMap: readonly Landing[] = [];
/** The landing whose point or name is there. */
export function siteAt(map: JafariMap, p: [number, number], radius: number): Landing | null {
  if (!onMap.length) return null;
  const hit = map.queryOverlays(p, radius).find((h) => h.overlay === SITES && h.index !== null);
  return (hit && onMap[hit.index!]) ?? null;
}
const nameOf = (l: Landing | null, lang: Language) => l && say(l.names, lang, l.id);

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
        ? data.landings.filter((l) => l.id === id).map((l) => ({
            key: `l/${l.id}`,
            position: l.position,
            kind: 'pin',
            label: say(l.names, lang, l.id),
            icon: kindIcon('landing_site'),
          }))
        : [],
    [open, data, id, lang],
  );
  const flying = useMemo(() => (sky.data?.orbits ?? []).filter((o) => orbits.includes(o.id)).flatMap((o) => ({ o, way: orbitLine(o, at, radius) })), [sky.data, orbits, at, radius]);
  usePins([...pins, ...flying.flatMap(({ o, way }): PinSpec[] => (way ? [{ key: `o/${o.id}`, position: way.now, kind: 'track', label: `${say(o.names, lang, o.id)}: ${c.missions.above}` }] : []))]);
  // A drawn point with a name, and the names of the map step around both. The keyboard has the list of the sheet.
  const sites = useMemo(() => (open && data ? [...data.landings].sort((a, b) => a.rank - b.rank) : []), [open, data]);
  const map = useMap();
  useOverlay(
    SITES,
    useMemo(
      (): Overlay | null =>
        sites.length
          ? {
              type: 'points', order: 22, width: 12, color: colors.route, outline: { color: colors.casing, width: 2 },
              coordinates: sites.map((l) => l.position), labels: sites.map((l) => (l.id === id ? '' : say(l.names, lang, l.id))),
            }
          : null,
      [sites, id, lang, colors],
    ),
  );
  useEffect(() => {
    onMap = sites;
    return () => void (onMap = []);
  }, [sites]);
  useHoverName(map, (p) => (map ? nameOf(siteAt(map, p, 3), lang) : null), () => sites.length > 0, sites);
  // The map has signs of its own for some of the landings.
  const points = sites.length > 0;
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
