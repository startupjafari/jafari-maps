import type { FlyerRef } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import { ApiError, isAbort } from '../../lib/api';
import { EMERGENCY, fixOf, getAircraft, getSatellites, kindFor, title } from '../../lib/flyers';
import { distance } from '../../lib/geo';
import { type Flyer, go, nav, useNav } from '../../lib/nav';
import { getShips, moves, shipFix, shipName } from '../../lib/ships';
import { cameraStore, useMap, useMapClick, viewBounds } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { AIRCRAFT_COLORS, pressed, SAT_COLORS, SHIP_COLORS, sky, useSky } from './store';

const HOUR = 3_600_000;
/** Metres from the middle to a corner. A larger view is asked about as the whole world. */
export const FAR = 1_600_000;
/** The map has to rest this long before a new area is asked about. */
const REST = 900;
const failed = (e: unknown) => (e instanceof ApiError ? e : new ApiError('client', 0, String(e)));
/** What waiting does not change is asked about rarely. */
const pause = (e: ApiError, usual: number) => (e.status === 409 || e.status === 403 || e.status === 404 ? 5 * 60_000 : Math.max(usual, (e.retryAfter ?? 0) * 1000));

/** Runs `once` again and again: it returns how long to wait, ms. Nobody asks while the page is hidden. */
function repeat(once: (s: AbortSignal) => Promise<number>, first: number) {
  const ctl = new AbortController();
  let timer: ReturnType<typeof setTimeout>;
  const plan = (ms: number) => {
    timer = setTimeout(run, ms);
  };
  const run = async () => {
    if (document.visibilityState === 'hidden') return document.addEventListener('visibilitychange', run, { once: true, signal: ctl.signal });
    try {
      const wait = await once(ctl.signal);
      if (!ctl.signal.aborted) plan(wait);
    } catch (e) {
      if (!isAbort(e) && !ctl.signal.aborted) throw e;
    }
  };
  plan(first);
  return () => {
    clearTimeout(timer);
    ctl.abort();
  };
}

function useSatellites(on: boolean) {
  useEffect(() => {
    if (!on) return;
    return repeat(async (signal) => {
      try {
        const satellites = await getSatellites(signal);
        sky.set({ satellites, noSatellites: null });
        return HOUR;
      } catch (e) {
        if (isAbort(e)) throw e;
        sky.set({ noSatellites: failed(e) });
        return pause(failed(e), 60_000);
      }
    }, 0);
  }, [on]);
}

/** The middle of what is seen and how far its corner is; steps of a degree keep a small move from being a new question. */
function area(): string {
  const b = viewBounds();
  const { center, zoom } = cameraStore.get();
  if (!b || zoom < 2.5) return 'far';
  const wide = b[2] >= b[0] ? b[2] - b[0] : b[2] - b[0] + 360;
  const reach = distance(center, [center[0] + wide / 2, Math.max(-89, Math.min(89, (b[3] - b[1]) / 2 + center[1]))]);
  if (reach > FAR || wide > 120) return 'far';
  return `${center.map((x) => x.toFixed(reach > 200_000 ? 0 : 1)).join(',')},${Math.ceil(reach / 50_000) * 50_000}`;
}

type Where = Parameters<typeof getAircraft>[0];
/** Asks about what is seen: `once` returns when to ask again, ms. */
function useAround(on: boolean, once: (where: Where, signal: AbortSignal) => Promise<number>, clear: () => void) {
  const map = useMap();
  useEffect(() => {
    if (!on || !map) return;
    let stop = () => {};
    let now = '';
    const look = () => {
      const next = area();
      if (next === now) return;
      now = next;
      stop();
      stop = () => {};
      sky.set({ far: next === 'far' });
      const [lon, lat, reach] = next.split(',').map(Number) as [number, number, number];
      const around = next === 'far' ? null : { at: [lon, lat] as [number, number], radius: reach };
      stop = repeat((signal) => once(around, signal), REST);
    };
    look();
    const off = map.on('moveend', look);
    return () => {
      off();
      stop();
      clear();
    };
  }, [on, map]);
}

/** Heard within half an hour. */
function lately<T extends { time: number }>(known: ReadonlyMap<string, T>, more: readonly (readonly [string, T])[]) {
  const old = Date.now() / 1000 - 1800;
  return new Map([...known, ...more].filter(([, x]) => x.time > old));
}

async function askAircraft(where: Where, signal: AbortSignal) {
  try {
    const sight = await getAircraft(where, signal);
    sky.set({ sight, noAircraft: null, known: lately(sky.get().known, sight.aircraft.map((a) => [a.id, a] as const)) });
    return sight.next * 1000;
  } catch (e) {
    if (isAbort(e)) throw e;
    sky.set({ noAircraft: failed(e) });
    return pause(failed(e), 60_000);
  }
}

async function askShips(where: Where, signal: AbortSignal) {
  try {
    const sea = await getShips(where, signal);
    sky.set({ sea, noShips: null, knownShips: lately(sky.get().knownShips, sea.ships.map((s) => [String(s.mmsi), s] as const)) });
    return sea.next * 1000;
  } catch (e) {
    if (isAbort(e)) throw e;
    sky.set({ noShips: failed(e) });
    return pause(failed(e), 60_000);
  }
}

/** The one the card is of, as the engine knows it. */
export function refOf(flyer: Flyer | null): FlyerRef | null {
  if (!flyer) return null;
  if (flyer.kind !== 'aircraft') return { kind: flyer.kind, key: Number(flyer.id) };
  const a = sky.get().known.get(flyer.id);
  return a ? { kind: 'aircraft', key: a.key } : null;
}

export default function FlyersOnMap() {
  const map = useMap();
  const { satellites: withSatellites, aircraft: withAircraft, ships: withShips } = useNav((n) => n.sky);
  const flyer = useNav((n) => (n.panel === 'flyer' ? n.flyer : null));
  useSatellites(withSatellites);
  useAround(withAircraft, askAircraft, () => sky.set({ sight: null, noAircraft: null }));
  useAround(withShips, askShips, () => sky.set({ sea: null, noShips: null }));
  const { satellites, hidden, country, sight, known, sea, knownShips } = useSky((s) => s);
  const chosen = flyer?.kind === 'satellite' ? Number(flyer.id) : null;

  const orbits = useMemo(
    () =>
      withSatellites && satellites
        ? satellites.all
            // The open one stays, whatever is taken off.
            .map((s) => ({ s, kind: kindFor(s, country) }))
            .filter(({ s, kind }) => s.id === chosen || !hidden.includes(kind))
            // Thousands of large ones would hide the map.
            .map(({ s, kind }) => ({ ...s.orbit, color: SAT_COLORS[kind], large: kind === 'station' || (kind === 'national' && s.kind !== 'internet') }))
        : null,
    [withSatellites, satellites, hidden, country, chosen !== null && hidden.length ? chosen : null],
  );
  useEffect(() => map?.setSatellites(orbits), [map, orbits]);
  useEffect(() => () => map?.setSatellites(null), [map]);

  useEffect(() => {
    const color = (a: { squawk: string | null; ground: boolean }) => (EMERGENCY.has(a.squawk ?? '') ? AIRCRAFT_COLORS.alarm : a.ground ? AIRCRAFT_COLORS.ground : AIRCRAFT_COLORS.air);
    map?.setAircraft(withAircraft && sight ? sight.aircraft.map((a) => fixOf(a, color(a))) : null);
  }, [map, withAircraft, sight]);
  useEffect(() => () => map?.setAircraft(null), [map]);

  // From afar the open one may not be among the few that came.
  const open = flyer?.kind === 'ship' ? knownShips.get(flyer.id) : undefined;
  useEffect(() => {
    const all = withShips && sea ? (open && !sea.ships.some((s) => s.mmsi === open.mmsi) ? [...sea.ships, open] : sea.ships) : null;
    map?.setShips(all && all.map((s) => shipFix(s, moves(s) ? SHIP_COLORS.moves : SHIP_COLORS.stands)));
  }, [map, withShips, sea, open]);
  useEffect(() => () => map?.setShips(null), [map]);

  const ref = useMemo(() => refOf(flyer), [flyer, known]);
  useEffect(() => map?.chooseFlyer(ref), [map, ref?.kind, ref?.key]);

  const any = !!orbits || (withAircraft && !!sight) || (withShips && !!sea);
  const at = (p: [number, number], radius: number) => {
    const [found] = any && map ? map.queryFlyers(p, radius) : [];
    if (!found) return null;
    if (found.kind === 'satellite') {
      const s = sky.get().satellites?.byId.get(found.key);
      return s ? { kind: found.kind, id: String(s.id), name: s.name } : null;
    }
    if (found.kind === 'ship') {
      const s = sky.get().knownShips.get(String(found.key));
      return s ? { kind: found.kind, id: String(s.mmsi).padStart(9, '0'), name: shipName(s) } : null;
    }
    const a = sky.get().sight?.aircraft.find((x) => x.key === found.key);
    return a ? { kind: found.kind, id: a.id, name: [title(a), a.model].filter(Boolean).join(', ') } : null;
  };
  useMapClick((e) => {
    const touch = e.originalEvent instanceof PointerEvent && e.originalEvent.pointerType === 'touch';
    const found = at(e.point, touch ? 14 : 7);
    if (!found) return false;
    pressed.id = found.id;
    go({ panel: 'flyer', flyer: { kind: found.kind, id: found.id } });
    return true;
  });
  // Over the names of everything on the ground.
  useHoverName(map, (p) => at(p, 7)?.name ?? null, () => Object.values(nav.get().sky).some(Boolean), undefined, 3);
  return null;
}
