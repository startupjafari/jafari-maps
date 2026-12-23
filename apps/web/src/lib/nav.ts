import type { Camera, LngLat } from '@jafari/maps';
import type { Avoid, Profile, Vehicle } from './api';
import { createStore, useStore } from './store';

export type Panel = 'search' | 'object' | 'here' | 'route' | 'measure' | 'places' | 'view' | 'about';
export type AdminTab = 'data' | 'users' | 'keys' | 'audit';

export interface Nav {
  dataset: string | null;
  camera: Camera | null;
  panel: Panel | null;
  q: string;
  object: string | null;
  here: LngLat | null;
  profile: Profile;
  /** At least two entries; null is a point not chosen yet. */
  via: (LngLat | null)[];
  avoid: Avoid[];
  /** Only what differs from the typical truck. */
  vehicle: Vehicle;
  alt: number;
  admin: AdminTab | null;
}

const PANELS: readonly Panel[] = ['search', 'object', 'here', 'route', 'measure', 'places', 'view', 'about'];
const PROFILES: readonly Profile[] = ['car', 'truck', 'foot', 'bicycle'];
const AVOID: readonly Avoid[] = ['motorway', 'unpaved', 'ferry'];
const ADMIN: readonly AdminTab[] = ['data', 'users', 'keys', 'audit'];
export const MAX_POINTS = 25;
/** The most the router accepts, metres and tonnes (routing::vehicle). */
export const VEHICLE_MAX = { height: 20, width: 20, length: 200, weight: 600, axle_load: 600 } as const;
export type Size = keyof typeof VEHICLE_MAX;
export const SIZES = Object.keys(VEHICLE_MAX) as Size[];

export const EMPTY: Nav = {
  dataset: null,
  camera: null,
  panel: null,
  q: '',
  object: null,
  here: null,
  profile: 'car',
  via: [null, null],
  avoid: [],
  vehicle: {},
  alt: 0,
  admin: null,
};

const point = (s: string | undefined): LngLat | null => {
  const [lat, lon, extra] = (s ?? '').split(',');
  if (!lat || !lon || extra !== undefined) return null;
  const p: LngLat = [Number(lon), Number(lat)];
  return Math.abs(p[0]) <= 180 && Math.abs(p[1]) <= 90 ? p : null;
};
const text = (p: LngLat, d = 5) => `${+p[1].toFixed(d)},${+p[0].toFixed(d)}`;

/** The state lives in the fragment, not in the query: a fragment is never sent
 *  to the server, so coordinates cannot end up in anybody's access log. */
export function parse(hash: string): Nav {
  const p = new URLSearchParams(hash.replace(/^#/, ''));
  const nav: Nav = { ...EMPTY };
  const at = (p.get('at') ?? '').split(',').map(Number);
  if (at.length >= 3 && at.every(Number.isFinite)) {
    const [lat, lon, zoom, bearing = 0, pitch = 0] = at as [number, number, number, number?, number?];
    if (Math.abs(lat) <= 90 && Math.abs(lon) <= 180)
      nav.camera = {
        center: [lon, lat],
        zoom: Math.min(22, Math.max(0, zoom)),
        bearing: ((bearing % 360) + 360) % 360,
        pitch: Math.min(70, Math.max(0, pitch)),
      };
  }
  const id = p.get('o');
  if (id && /^[nwro]\d{1,20}$/.test(id)) nav.object = id;
  nav.here = point(p.get('here') ?? undefined);
  nav.dataset = p.get('d')?.slice(0, 64) || null;
  nav.q = (p.get('q') ?? '').slice(0, 200);
  nav.profile = PROFILES.find((x) => x === p.get('by')) ?? 'car';
  nav.avoid = AVOID.filter((x) => p.get('no')?.split(',').includes(x));
  // `truck=height,width,length,weight,axle_load,hazmat`; an empty place is a typical value.
  const truck = (p.get('truck') ?? '').split(',');
  nav.vehicle = {};
  SIZES.forEach((k, i) => {
    const v = Number(truck[i]);
    if (truck[i] && v > 0 && v <= VEHICLE_MAX[k]) nav.vehicle[k] = v;
  });
  if (truck[5] === '1') nav.vehicle.hazmat = true;
  nav.alt = Math.min(9, Math.max(0, Math.trunc(Number(p.get('alt'))) || 0));
  const via = (p.get('via') ?? '').split(';').slice(0, MAX_POINTS).map(point);
  if (via.length >= 2) nav.via = via;
  nav.admin = ADMIN.find((x) => x === p.get('admin')) ?? null;
  const panel = PANELS.find((x) => x === p.get('p')) ?? null;
  // A panel without its subject cannot be shown; a subject without a panel opens it.
  if (panel === 'object' || panel === 'here') nav.panel = nav[panel] ? panel : null;
  else nav.panel = panel ?? (nav.object ? 'object' : nav.here ? 'here' : nav.via.some(Boolean) ? 'route' : nav.q ? 'search' : null);
  return nav;
}

export function serialize(n: Nav): string {
  const out: string[] = [];
  const add = (k: string, v: string | number) => out.push(`${k}=${encodeURIComponent(v).replace(/%2C/g, ',').replace(/%3B/g, ';')}`);
  if (n.camera) {
    const { center, zoom, bearing, pitch } = n.camera;
    const tilt = Math.round(bearing) % 360 || Math.round(pitch) ? `,${Math.round(bearing) % 360},${Math.round(pitch)}` : '';
    add('at', `${text(center)},${+zoom.toFixed(2)}${tilt}`);
  }
  if (n.dataset) add('d', n.dataset);
  if (n.admin) add('admin', n.admin);
  if (n.panel) add('p', n.panel);
  if (n.q && (n.panel === 'search' || n.panel === 'object')) add('q', n.q);
  if (n.object && n.panel === 'object') add('o', n.object);
  if (n.here && n.panel === 'here') add('here', text(n.here, 6));
  if (n.panel === 'route') {
    if (n.profile !== 'car') add('by', n.profile);
    if (n.via.some(Boolean) || n.via.length > 2) add('via', n.via.map((p) => (p ? text(p) : '')).join(';'));
    if (n.avoid.length) add('no', n.avoid.join(','));
    if (n.profile === 'truck' && Object.keys(n.vehicle).length) add('truck', [...SIZES.map((k) => n.vehicle[k] ?? ''), n.vehicle.hazmat ? 1 : ''].join(',').replace(/,+$/, ''));
    if (n.alt) add('alt', n.alt);
  }
  return out.length ? `#${out.join('&')}` : '';
}

export const nav = createStore<Nav>(parse(location.hash));
export const useNav = <R>(select: (n: Nav) => R) => useStore(nav, select);

/** Steps made inside the app: tells "back" from "leave the site". */
let depth: number = history.state?.jm ?? 0;

const url = (n: Nav) => location.pathname + location.search + serialize(n);

/** A step the Back button should undo. */
export function go(patch: Partial<Nav>) {
  nav.set(patch);
  const next = url(nav.get());
  if (next === location.pathname + location.search + location.hash) return;
  depth += 1;
  history.pushState({ jm: depth }, '', next);
}

/** The same place, described better: camera, chosen alternative, typed points. */
export function refine(patch: Partial<Nav>) {
  nav.set(patch);
  history.replaceState({ jm: depth }, '', url(nav.get()));
}

export function back(fallback: Partial<Nav>) {
  if (depth > 0) history.back();
  else refine(fallback);
}

/** `restored` runs when the user moved through history or edited the address. */
export function listen(restored: (n: Nav, prev: Nav) => void) {
  const onPop = () => {
    const prev = nav.get();
    depth = history.state?.jm ?? 0;
    const next = parse(location.hash);
    // The address omits what the open panel does not need; keep it in memory.
    if (next.panel !== 'route') Object.assign(next, { via: prev.via, profile: prev.profile, avoid: prev.avoid, vehicle: prev.vehicle, alt: prev.alt });
    if (next.panel !== 'search' && next.panel !== 'object') next.q = prev.q;
    next.dataset ??= prev.dataset;
    nav.set(next);
    restored(nav.get(), prev);
  };
  addEventListener('popstate', onPop);
  return () => removeEventListener('popstate', onPop);
}
