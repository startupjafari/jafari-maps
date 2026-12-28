import type { Camera, LngLat, MapStyle } from '@jafari/maps';
import type { Avoid, Profile, Vehicle } from './api';
import { createStore, useStore } from './store';

/** The map in a frame of another site: only looked at, everything else is a link away. */
export const EMBED = location.pathname === '/embed';

export type Panel = 'search' | 'object' | 'thing' | 'here' | 'route' | 'layers' | 'measure' | 'places' | 'about' | 'stats' | 'weather' | 'analytics' | 'command' | 'flyer' | 'missions';
export type AdminTab = 'updates' | 'sources' | 'hub' | 'users' | 'keys' | 'channels' | 'nano' | 'audit';

/** Something that moves: a satellite by its catalogue number, an aircraft by the address of its transponder, a ship by its MMSI. */
export interface Flyer {
  kind: 'satellite' | 'aircraft' | 'ship';
  id: string;
}
export interface Sky {
  satellites: boolean;
  aircraft: boolean;
  ships: boolean;
}
export const SKY_OF = { satellite: 'satellites', aircraft: 'aircraft', ship: 'ships' } as const satisfies Record<Flyer['kind'], keyof Sky>;
export interface Thing {
  source: string;
  id: string;
}
/** `true`: on, whole; a list: on, only these subcategories; `false`: a part of the map itself is hidden. */
export type LayerChoice = boolean | readonly string[];
export type LayerChoices = Readonly<Record<string, LayerChoice>>;

export const HEX_LOOKS = ['cells', 'columns', 'heat'] as const;
export const MEASURES = ['count', 'density', 'per_thousand', 'population', 'population_density'] as const;
export type Measure = (typeof MEASURES)[number];
/** What is counted by cells of the map, features/analytics. Its layers are its own: the marks need not be on the map. */
export interface Hexes {
  look: (typeof HEX_LOOKS)[number];
  measure: Measure;
  layers: LayerChoices;
}

/** Layers of another body in the order they were put on: opacity in percent, `null` is that of the catalogue. Landings, tracks and orbits are among them, features/planet/missions. */
export type BodyLayers = Readonly<Record<string, number | null>>;

export interface Nav {
  /** Another body than the Earth, features/planet. What is of the Earth alone waits in memory and is not in the address. */
  body: string | null;
  bodyLayers: BodyLayers;
  /** The moment the Sun stands for, ms; `null`: now. */
  time: number | null;
  /** Even light instead of that of the Sun. */
  even: boolean;
  /** The body as a plane instead of a globe. */
  flat: boolean;
  dataset: string | null;
  camera: Camera | null;
  panel: Panel | null;
  q: string;
  object: string | null;
  /** An object of a data source: not one of the map itself. */
  thing: Thing | null;
  /** Thematic layers the user has switched, by id. */
  layers: LayerChoices;
  /** A territory of the official statistics, by its code: KATO, or ISO of a country. */
  area: string | null;
  here: LngLat | null;
  profile: Profile;
  /** At least two entries; null is a point not chosen yet. */
  via: (LngLat | null)[];
  avoid: Avoid[];
  /** Only what differs from the typical truck. */
  vehicle: Vehicle;
  alt: number;
  admin: AdminTab | null;
  /** The data source opened in the administration. */
  source: string | null;
  /** A look the link asks for; `null`: that of the settings. */
  style: MapStyle | null;
  /** The situation centre is on: its events lie over everything else, whatever panel is open. */
  events: boolean;
  /** What flies is on the map: features/sky. */
  sky: Sky;
  flyer: Flyer | null;
  /** `null`: nothing is counted. */
  hexes: Hexes | null;
  /** A request to Jafari Nano that came with a link. Read once: the address does not keep it. */
  ask: string | null;
}

/** Parts that are being built: an address cannot open them. A part that is ready leaves the list. */
const COMING: ReadonlySet<Panel | AdminTab> = new Set();

const PANELS = (['search', 'object', 'thing', 'here', 'route', 'layers', 'measure', 'places', 'about', 'stats', 'weather', 'analytics', 'command', 'flyer'] satisfies Panel[]).filter((p) => !COMING.has(p));
const PROFILES: readonly Profile[] = ['car', 'truck', 'foot', 'bicycle'];
const AVOID: readonly Avoid[] = ['motorway', 'unpaved', 'ferry', 'toll'];
const ADMIN = (['updates', 'sources', 'hub', 'users', 'keys', 'channels', 'nano', 'audit'] satisfies AdminTab[]).filter((x) => !COMING.has(x));
export const MAP_STYLES = ['midnight', 'light', 'satellite', 'tactical', 'terrain', 'mono'] as const satisfies readonly MapStyle[];
export const MAX_POINTS = 25;
/** As many as the server answers for at once. */
export const MAX_LAYERS = 12;
/** The most the router accepts, metres and tonnes (routing::vehicle). */
export const VEHICLE_MAX = { height: 20, width: 20, length: 200, weight: 600, axle_load: 600 } as const;
export type Size = keyof typeof VEHICLE_MAX;
export const SIZES = Object.keys(VEHICLE_MAX) as Size[];

/** At a pole of the Earth the same globe has a smaller zoom than anywhere else; the engine keeps the exact limit of every latitude. */
const LEAST_ZOOM = -3.6;

export const EMPTY: Nav = {
  body: null,
  bodyLayers: {},
  time: null,
  even: false,
  flat: false,
  dataset: null,
  camera: null,
  panel: null,
  q: '',
  object: null,
  thing: null,
  layers: {},
  area: null,
  here: null,
  profile: 'car',
  via: [null, null],
  avoid: [],
  vehicle: {},
  alt: 0,
  admin: null,
  source: null,
  style: null,
  events: false,
  sky: { satellites: false, aircraft: false, ships: false },
  flyer: null,
  hexes: null,
  ask: null,
};

const point = (s: string | undefined): LngLat | null => {
  const [lat, lon, extra] = (s ?? '').split(',');
  if (!lat || !lon || extra !== undefined) return null;
  const p: LngLat = [Number(lon), Number(lat)];
  return Math.abs(p[0]) <= 180 && Math.abs(p[1]) <= 90 ? p : null;
};
const text = (p: LngLat, d = 5) => `${+p[1].toFixed(d)},${+p[0].toFixed(d)}`;


const LAYER_ID = /^[a-z0-9][a-z0-9_-]{0,63}$/;

/** `l=education:school.college,banks,-water`: a colon before subcategories, a minus before a hidden part of the map. */
export function parseLayers(value: string): LayerChoices {
  const out: Record<string, LayerChoice> = {};
  let on = 0;
  for (const item of value.slice(0, 4000).split(',')) {
    const hidden = item.startsWith('-');
    const [id = '', kinds] = (hidden ? item.slice(1) : item).split(':');
    if (!LAYER_ID.test(id) || Object.hasOwn(out, id)) continue;
    if (hidden) {
      if (Object.keys(out).length < 64) out[id] = false;
      continue;
    }
    if (on === MAX_LAYERS) continue;
    on += 1;
    const list = [...new Set((kinds ?? '').split('.').filter((k) => LAYER_ID.test(k)))].slice(0, 100);
    out[id] = list.length ? list : true;
  }
  return out;
}
export const layersText = (l: LayerChoices) =>
  Object.entries(l)
    .map(([id, c]) => (c === false ? `-${id}` : c === true ? id : `${id}:${c.join('.')}`))
    .join(',');

/** `an=columns.per_thousand` and its layers in `al`, written as those of the map. */
function parseHexes(an: string | null, al: string | null): Hexes | null {
  const [a, b] = (an ?? '').split('.');
  const look = HEX_LOOKS.find((x) => x === a);
  const measure = MEASURES.find((x) => x === b);
  return look && measure ? { look, measure, layers: Object.fromEntries(Object.entries(parseLayers(al ?? '')).filter(([, c]) => c !== false)) } : null;
}


/** What can be open on another body. */
const BODY_PANELS = ['search', 'object', 'here', 'layers', 'missions', 'places', 'weather', 'analytics', 'measure', 'about'] as const satisfies readonly Panel[];
const BODY_ID = /^[a-z][a-z0-9-]{1,30}$/;
const BODY_OBJECT = /^[\w.:~-]{1,80}$/;

/** `#body=moon&at=…&pl=lola,ice:40&po=n12&t=2026-12-28T12:00Z`. */
function parseBody(p: URLSearchParams, nav: Nav, body: string): Nav {
  nav.body = body;
  const layers: Record<string, number | null> = {};
  for (const item of (p.get('pl') ?? '').slice(0, 2000).split(',')) {
    const [id = '', opacity] = item.split(':');
    if (!LAYER_ID.test(id) || Object.keys(layers).length === 16) continue;
    const v = Math.round(Number(opacity));
    layers[id] = opacity && v >= 0 && v <= 100 ? v : null;
  }
  nav.bodyLayers = layers;
  nav.ask = p.get('ask')?.slice(0, 1200) || null;
  const t = p.get('t');
  const at = Date.parse(t ?? '');
  nav.time = Number.isFinite(at) ? at : null;
  // `t=off` is what it was called at first.
  nav.even = p.get('light') === 'off' || t === 'off';
  nav.flat = p.get('flat') === '1';
  const id = p.get('po');
  if (id && BODY_OBJECT.test(id)) nav.object = id;
  const panel = BODY_PANELS.find((x) => x === p.get('p')) ?? null;
  nav.panel = panel === 'object' || panel === 'here' ? (nav[panel] ? panel : null) : (panel ?? (nav.object ? 'object' : nav.here ? 'here' : nav.q ? 'search' : null));
  return nav;
}

function serializeBody(n: Nav, add: (k: string, v: string | number) => void) {
  const layers = Object.entries(n.bodyLayers).map(([id, v]) => (v === null ? id : `${id}:${v}`));
  if (layers.length) add('pl', layers.join(','));
  if (n.time !== null) add('t', new Date(n.time).toISOString().replace(/:00\.000Z$/, 'Z'));
  if (n.even) add('light', 'off');
  if (n.flat) add('flat', 1);
  if (n.admin) add('admin', n.admin);
  if (n.admin === 'sources' && n.source) add('src', n.source);
  if (n.panel) add('p', n.panel);
  if (n.q && (n.panel === 'search' || n.panel === 'object')) add('q', n.q);
  if (n.object && n.panel === 'object') add('po', n.object);
  if (n.here && (n.panel === 'here' || n.panel === 'weather')) add('here', text(n.here, 6));
}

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
        zoom: Math.min(22, Math.max(p.get('body') && p.get('body') !== 'earth' ? 0 : LEAST_ZOOM, zoom)),
        bearing: ((bearing % 360) + 360) % 360,
        // Without air one can look along the ground; the engine keeps its own limit for every zoom.
        pitch: Math.min(p.get('body') ? 88 : 70, Math.max(0, pitch)),
      };
  }
  nav.here = point(p.get('here') ?? undefined);
  nav.q = (p.get('q') ?? '').slice(0, 200);
  // `data` is what the updates were called before 0.3.
  nav.admin = p.get('admin') === 'data' ? 'updates' : (ADMIN.find((x) => x === p.get('admin')) ?? null);
  const source = p.get('src');
  if (nav.admin === 'sources' && source && /^[a-z0-9-]{1,64}$/.test(source)) nav.source = source;
  const body = p.get('body');
  if (body && body !== 'earth' && BODY_ID.test(body)) return parseBody(p, nav, body);
  const id = p.get('o');
  if (id && /^[nwro]\d{1,20}$/.test(id)) nav.object = id;
  const [from = '', ...rest] = (p.get('so') ?? '').split('/');
  const what = rest.join('/');
  if (LAYER_ID.test(from) && what && what.length <= 300) nav.thing = { source: from, id: what };
  nav.layers = parseLayers(p.get('l') ?? '');
  const area = p.get('area');
  if (area && /^(\d{9}|[A-Z]{3})$/.test(area)) nav.area = area;
  nav.dataset = p.get('d')?.slice(0, 64) || null;
  nav.ask = p.get('ask')?.slice(0, 1200) || null;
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
  nav.style = MAP_STYLES.find((x) => x === p.get('st')) ?? null;
  nav.hexes = parseHexes(p.get('an'), p.get('al'));
  const fly = (p.get('fly') ?? '').split(',');
  nav.sky = { satellites: fly.includes('satellites'), aircraft: fly.includes('aircraft'), ships: fly.includes('ships') };
  const fo = p.get('fo') ?? '';
  if (/^(?:satellite\/\d{1,9}|aircraft\/~?[0-9a-f]{6}|ship\/\d{9})$/.test(fo)) {
    const [kind, id] = fo.split('/') as [Flyer['kind'], string];
    nav.flyer = { kind, id };
  }
  const panel = PANELS.find((x) => x === p.get('p')) ?? null;
  // A panel without its subject cannot be shown; a subject without a panel opens it.
  if (panel === 'object' || panel === 'here' || panel === 'thing' || panel === 'flyer') nav.panel = nav[panel] ? panel : null;
  else nav.panel = panel ?? (nav.object ? 'object' : nav.thing ? 'thing' : nav.flyer ? 'flyer' : nav.here ? 'here' : nav.via.some(Boolean) ? 'route' : nav.q ? 'search' : null);
  nav.events = p.get('ev') === '1' || nav.panel === 'command';
  return nav;
}

export function serialize(n: Nav): string {
  const out: string[] = [];
  const add = (k: string, v: string | number) => out.push(`${k}=${encodeURIComponent(v).replace(/%2C/g, ',').replace(/%3B/g, ';').replace(/%3A/g, ':').replace(/%2F/g, '/')}`);
  if (n.body) add('body', n.body);
  if (n.camera) {
    const { center, zoom, bearing, pitch } = n.camera;
    const tilt = Math.round(bearing) % 360 || Math.round(pitch) ? `,${Math.round(bearing) % 360},${Math.round(pitch)}` : '';
    add('at', `${text(center)},${+zoom.toFixed(2)}${tilt}`);
  }
  if (n.body) {
    serializeBody(n, add);
    return `#${out.join('&')}`;
  }
  if (n.dataset) add('d', n.dataset);
  if (Object.keys(n.layers).length) add('l', layersText(n.layers));
  if (n.style) add('st', n.style);
  if (n.hexes) add('an', `${n.hexes.look}.${n.hexes.measure}`);
  if (n.hexes && Object.keys(n.hexes.layers).length) add('al', layersText(n.hexes.layers));
  if (n.events) add('ev', 1);
  const fly = Object.values(SKY_OF).filter((k) => n.sky[k]);
  if (fly.length) add('fly', fly.join(','));
  if (n.admin) add('admin', n.admin);
  if (n.admin === 'sources' && n.source) add('src', n.source);
  if (n.panel) add('p', n.panel);
  if (n.q && (n.panel === 'search' || n.panel === 'object')) add('q', n.q);
  if (n.object && n.panel === 'object') add('o', n.object);
  if (n.thing && n.panel === 'thing') add('so', `${n.thing.source}/${n.thing.id}`);
  if (n.flyer && n.panel === 'flyer') add('fo', `${n.flyer.kind}/${n.flyer.id}`);
  if (n.area && n.panel === 'stats') add('area', n.area);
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

/** How each world was left, by its body ('' is the Earth); the tab remembers it when the page is loaded anew. */
const LEFT = 'jm.left.';
/** What a show has put over the map does not stay in the world that is left. */
let leaving: () => Partial<Nav> = () => ({});
export const setLeaving = (f: typeof leaving) => void (leaving = f);
const left = new Map<string, Nav>();
function leave(n: Nav) {
  left.set(n.body ?? '', n);
  try {
    sessionStorage.setItem(LEFT + (n.body ?? ''), serialize(n));
  } catch {
    // Then that world begins anew after a reload.
  }
}
function leftAt(body: string | null): Nav {
  const kept = left.get(body ?? '');
  if (kept) return kept;
  try {
    return { ...parse(sessionStorage.getItem(LEFT + (body ?? '')) ?? ''), body };
  } catch {
    return { ...EMPTY, body };
  }
}

/** To another world, `null` is the Earth: as it was left, unless `patch` says where to. */
export function toBody(body: string | null, patch: Partial<Nav> = {}) {
  if (body === nav.get().body) return go(patch);
  const now = { ...nav.get(), ...leaving() };
  leave(now);
  const kept = leftAt(body);
  // What of the Earth is not in the address of another body waits in memory there.
  const earth = body ? { ...now, bodyLayers: kept.bodyLayers, time: kept.time, even: kept.even, flat: kept.flat } : kept;
  const { camera, panel, object, here, q } = kept;
  go({ ...earth, camera, panel, object, here, q, body, admin: null, ...patch });
}

/** The situation centre with its sheet, where everything about it is. */
export const openCentre = () => go({ panel: 'command', events: true });
/** On and off, without leaving what is open. */
export const toggleCentre = () => {
  const { events, panel } = nav.get();
  go({ events: !events, panel: events && panel === 'command' ? null : panel });
};

/** Satellites or aircraft on and off; the card of one that is taken off closes. */
export function toggleSky(what: keyof Sky) {
  const { sky, panel, flyer } = nav.get();
  const mine = panel === 'flyer' && !!flyer && SKY_OF[flyer.kind] === what;
  go({ sky: { ...sky, [what]: !sky[what] }, ...(mine && sky[what] ? { panel: null, flyer: null } : {}) });
}

export function back(fallback: Partial<Nav>) {
  if (depth > 0) history.back();
  else refine(fallback);
}

let restored: ((n: Nav, prev: Nav) => void) | null = null;

function onPop() {
  const prev = nav.get();
  depth = history.state?.jm ?? 0;
  const next = parse(location.hash);
  // "Back" returns to the previous task on the same map: layers and looks switched since then stay.
  // An address typed or pasted by hand has no state and is taken as it is.
  const kept = history.state?.jm !== undefined;
  if (kept && !next.body && !prev.body) Object.assign(next, { layers: prev.layers, style: prev.style, hexes: prev.hexes, sky: prev.sky, events: prev.events || next.panel === 'command' });
  const same = next.body === prev.body;
  if (kept && same && next.body) Object.assign(next, { bodyLayers: prev.bodyLayers, time: prev.time, even: prev.even, flat: prev.flat });
  if (!same) leave({ ...prev, ...leaving() });
  // The address omits what the open panel does not need; keep it in memory. What the Earth had waits for the way back.
  const was = next.body || same ? prev : leftAt(null);
  if (next.panel !== 'route') Object.assign(next, { via: was.via, profile: was.profile, avoid: was.avoid, vehicle: was.vehicle, alt: was.alt });
  if (same && next.panel !== 'search' && next.panel !== 'object') next.q = prev.q;
  next.dataset ??= prev.dataset;
  nav.set(next);
  if (kept) history.replaceState({ jm: depth }, '', url(nav.get()));
  restored?.(nav.get(), prev);
}
// From the first moment, not from the first render: an address changed in between would be lost.
addEventListener('popstate', onPop);

/** `then` runs when the user moved through history or edited the address. */
export function listen(then: (n: Nav, prev: Nav) => void) {
  restored = then;
  return () => {
    restored = null;
  };
}
