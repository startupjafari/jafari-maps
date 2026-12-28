import type { LngLat } from '@jafari/maps';
import { settings } from '../../lib/settings';
import { ApiError, getRoute, isAbort, type Route, type RouteRequest } from '../../lib/api';
import { createStore, useStore } from '../../lib/store';
import { type Fix, movement, type Progress, Tracker } from '../../lib/track';
import { setMe } from '../../map/me';

/* A trip under way. It outlives the route sheet: a look at a place on the map must not end it.
 * Positions stay in memory; one leaves the browser only as the start of a new route, to our own server. */

type Ask = Pick<RouteRequest, 'profile' | 'avoid' | 'vehicle'> & { dataset: string };
interface Trip {
  ask: Ask;
  route: Route;
  /** Of `route`, with the letters and names they had in the plan; the first may be where a new route began. */
  points: readonly { position: LngLat; letter: string | null; name: string }[];
  progress: Progress | null;
  /** `rough`: the error is too large to tell a street; `silent`: no news for a while. */
  signal: 'waiting' | 'ok' | 'rough' | 'silent' | 'lost' | 'denied';
  accuracy: number;
  /** The last attempt at another route: under way, or why it failed. */
  detour: 'asking' | ApiError | null;
  arrived: boolean;
  /** The map goes along until a person moves it. */
  camera: boolean;
}

export const trip = createStore<{ now: Trip | null }>({ now: null });
export const useTrip = <R>(select: (t: Trip | null) => R) => useStore(trip, (s) => select(s.now));

/** Beyond this a position says nothing about streets; asking for routes from it would be guessing. */
const ROUGH = 150;
const SILENCE = 30_000;
/** Between requests; doubles after every failure. docs/ROUTING.md asks for 5 to 10 seconds. */
const PAUSE = 8_000;
const PAUSE_MAX = 60_000;

let tracker: Tracker | null = null;
let fix: Fix | null = null;
let heard = 0;
let next = 0;
let failures = 0;
let request: AbortController | null = null;
let stopWatching: (() => void) | null = null;

const patch = (p: Partial<Trip>) => {
  const { now } = trip.get();
  if (now) trip.set({ now: { ...now, ...p } });
};
export const holdCamera = (camera: boolean) => trip.get().now && trip.get().now!.camera !== camera && patch({ camera });

export function start(ask: Ask, route: Route, points: Trip['points']) {
  stop();
  tracker = Tracker.of(route);
  if (!tracker) return;
  trip.set({ now: { ask, route, points, progress: null, signal: 'waiting', accuracy: 0, detour: null, arrived: false, camera: true } });
  watch();
}

export function stop() {
  stopWatching?.();
  request?.abort();
  request = tracker = fix = null;
  next = failures = 0;
  trip.set({ now: null });
}

/** Also "try again" after a refusal. */
export function watch() {
  stopWatching?.();
  patch({ signal: 'waiting' });
  heard = Date.now();
  const id = navigator.geolocation.watchPosition(onFix, onError, { enableHighAccuracy: true, maximumAge: 1000, timeout: SILENCE });
  const timer = setInterval(tick, 1000);
  const online = () => {
    next = 0;
    tick();
  };
  addEventListener('online', online);
  // Phones put out the screen, and with it the receiver.
  let lock: WakeLockSentinel | null = null;
  let over = false;
  const awake = () => {
    if (document.visibilityState !== 'visible' || (lock && !lock.released)) return;
    navigator.wakeLock?.request('screen').then(
      (l) => (over ? void l.release() : (lock = l)),
      () => {}, // Refused on low battery: the trip goes on without it.
    );
  };
  awake();
  document.addEventListener('visibilitychange', awake);
  stopWatching = () => {
    over = true;
    navigator.geolocation.clearWatch(id);
    clearInterval(timer);
    removeEventListener('online', online);
    document.removeEventListener('visibilitychange', awake);
    void lock?.release().catch(() => {});
    stopWatching = null;
  };
}

function onFix({ coords }: GeolocationPosition) {
  const { now } = trip.get();
  if (!now || !tracker || now.arrived) return;
  heard = Date.now();
  const position: LngLat = [coords.longitude, coords.latitude];
  setMe(position, coords.accuracy);
  if (coords.accuracy > ROUGH) return patch({ signal: 'rough', accuracy: coords.accuracy });
  fix = { position, bearing: coords.heading, speed: coords.speed, accuracy: coords.accuracy };
  const progress = tracker.follow(fix, now.progress);
  patch({ signal: 'ok', accuracy: coords.accuracy, progress });
  if (progress.status === 'arrived') {
    request?.abort();
    stopWatching?.();
    patch({ arrived: true, detour: null });
  } else if (progress.status === 'on_route') {
    // Back on it: the other route is not needed any more.
    request?.abort();
    failures = 0;
    if (now.detour) patch({ detour: null });
  } else void detour();
}

function onError(e: GeolocationPositionError) {
  if (e.code !== e.PERMISSION_DENIED) return patch({ signal: 'lost' });
  stopWatching?.();
  request?.abort();
  patch({ signal: 'denied', detour: null });
}

function tick() {
  const { now } = trip.get();
  if (now?.signal === 'ok' && Date.now() - heard > SILENCE) patch({ signal: 'silent' });
  void detour();
}

/** Asks for a route from here, not more often than allowed. The old one stays until the answer. */
async function detour() {
  const { now } = trip.get();
  if (!now || now.progress?.status !== 'off_route' || now.signal !== 'ok' || !fix || request || Date.now() < next) return;
  const ctl = (request = new AbortController());
  const from = fix.position;
  const ahead = now.points.slice(now.progress.leg + 1);
  const { dataset, profile, avoid, vehicle } = now.ask;
  const bearing = movement(fix);
  next = Date.now() + PAUSE;
  // A failure stays in view while the next attempt runs, or the message would blink.
  if (!now.detour) patch({ detour: 'asking' });
  try {
    const { routes } = await getRoute(
      { profile, avoid, ...(vehicle && { vehicle }), points: [from, ...ahead.map((p) => p.position)], alternatives: 0, lang: settings.get().language, ...(bearing !== null && { depart_bearing: bearing }) },
      dataset,
      ctl.signal,
    );
    const route = routes[0];
    const other = route && Tracker.of(route);
    if (!other) throw new ApiError('no_route', 404, 'nothing to follow');
    if (ctl.signal.aborted) return;
    tracker = other;
    failures = 0;
    patch({ route, points: [{ position: from, letter: null, name: '' }, ...ahead], progress: fix && other.follow(fix, null), detour: null });
  } catch (e) {
    if (ctl.signal.aborted || isAbort(e)) return;
    const error = e instanceof ApiError ? e : new ApiError('client', 0, String(e));
    failures += 1;
    next = Date.now() + Math.max((error.retryAfter ?? 0) * 1000, Math.min(PAUSE_MAX, PAUSE * 2 ** (failures - 1)));
    patch({ detour: error });
  } finally {
    if (request === ctl) request = null;
  }
}
