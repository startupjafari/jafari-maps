import type {
  Bounds,
  Camera,
  DatasetInfo,
  JafariMap,
  LngLat,
  MapError,
  MapPointerEvent,
  MapStyle,
  Overlay,
  Padding,
  Passage,
} from '@jafari/maps';
import type { LucideIcon } from 'lucide-react';
import { createElement, useEffect, useMemo, useRef } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { centreFor, inBounds, seen } from '../lib/geo';
import { frameOf } from '../lib/world';
import { isPhone } from '../lib/media';
import { nav, refine, toBody } from '../lib/nav';
import { resolved, settings, useTheme } from '../lib/settings';
import { createStore, useStore } from '../lib/store';
import { earthAt } from './earth';
import { AutoQuality, remembered, watchQuality } from './quality';

interface MapState {
  map: JafariMap | null;
  /** The body this map is of; `null` is the Earth. It follows the address: while they differ, the map is on its way. */
  world: string | null;
  /** On the way to another world: its map takes the place of this one at the end. */
  going: boolean;
  /** The first complete picture is on the screen. */
  loaded: boolean;
  error: MapError | null;
}
export const mapState = createStore<MapState>({ map: null, world: null, going: false, loaded: false, error: null });
export const useMap = () => useStore(mapState, (s) => s.map);

/** Follows every frame of a gesture; only the instruments subscribe to it. */
export const cameraStore = createStore<Camera>({ center: [0, 0], zoom: 0, bearing: 0, pitch: 0 });

type ClickHandler = (e: MapPointerEvent) => boolean;
/** Tools that want the next click (route points, ruler), last registered first. */
const clickHandlers: ClickHandler[] = [];
export function useMapClick(handler: ClickHandler | null) {
  const ref = useRef(handler);
  ref.current = handler;
  const on = !!handler;
  useEffect(() => {
    if (!on) return;
    const f: ClickHandler = (e) => ref.current?.(e) ?? false;
    clickHandlers.unshift(f);
    return () => void clickHandlers.splice(clickHandlers.indexOf(f), 1);
  }, [on]);
}

/** What the open sheet covers. The map itself stays where it is when a sheet opens or closes;
 *  only moves that must show something (`fly`, `framing`, `reveal`) go to the free part. */
let covered: Required<Padding> = { top: 0, right: 0, bottom: 0, left: 0 };
export function setCovered(p: Padding) {
  covered = { top: 0, right: 0, bottom: 0, left: 0, ...p };
  tellCovered?.();
}
let tellCovered: (() => void) | null = null;
/** What the islands and the sheet cover now, and `f` runs when that changes. */
export function onCovered(f: (() => void) | null): Required<Padding> {
  tellCovered = f;
  return { ...covered, top: covered.top + dock() };
}

interface Handlers {
  click(e: MapPointerEvent): void;
  contextmenu(e: MapPointerEvent): void;
}
/** What the parts of the world on the screen do with a press nobody else has taken. */
let handlers: Handlers | null = null;
export function useMapHandlers(own: Handlers) {
  const latest = useRef(own);
  latest.current = own;
  useEffect(() => {
    const mine: Handlers = { click: (e) => latest.current.click(e), contextmenu: (e) => latest.current.contextmenu(e) };
    handlers = mine;
    return () => {
      if (handlers === mine) handlers = null;
    };
  }, []);
}

/** A map to be made: the Earth or another body. */
export interface World {
  /** `null` is the Earth. */
  id: string | null;
  dataset: DatasetInfo;
  /** What of it is shown first when the address does not say; an area is fitted into the window. */
  first(side: number): Camera | Bounds;
  style(): MapStyle;
  /** Everything the first picture needs. */
  set(map: JafariMap): void;
  /** Runs while the map lives. */
  follow?(map: JafariMap): () => void;
}

export function earthWorld(dataset: DatasetInfo, home: Bounds = frameOf(dataset)): World {
  return {
    id: null,
    dataset,
    first: (side) => (home[2] - home[0] >= 359 ? earthAt(side) : home),
    style: () => resolved.get().style,
    set(m) {
      m.setBuildings3d(true);
      m.setDisputedBorders('dashed');
      // Always the Earth itself: closer to the ground the engine makes it flat.
      m.setProjection('globe');
      if (dataset.terrain) m.setRelief({ shading: true, contours: true, surface: true, slopes: true });
    },
    follow: (m) => resolved.subscribe(() => m.setStyle(resolved.get().style)),
  };
}

let auto: AutoQuality | null = null;
let alive: { map: JafariMap; off: (() => void)[] } | null = null;
/** The world of the map, also while its engine is on the way. */
let at: World | null = null;
export const worldNow = () => at;
let passage: Passage | null = null;
/** Every start and stop: what was begun before it is out of date. */
let round = 0;

/** The page and the map show the same world, so what the map tells belongs to the address. */
const settled = () => !passage && nav.get().body === mapState.get().world;

function attach(m: JafariMap, world: World, container: HTMLElement) {
  const off = [
    watchQuality(m, auto!),
    m.on('move', (c) => cameraStore.set(c)),
    m.on('moveend', (c) => {
      cameraStore.set(c);
      if (settled()) refine({ camera: c });
    }),
    m.on('load', () => mapState.set({ loaded: true })),
    m.on('idle', () => mapState.set({ loaded: true })),
    m.on('click', (e) => {
      if (passage) return;
      if (e.body) return pressed?.();
      if (!clickHandlers.some((h) => h(e))) handlers?.click(e);
    }),
    m.on('contextmenu', (e) => {
      if (!passage && !e.body) handlers?.contextmenu(e);
    }),
    m.on('hover', (f) => container.toggleAttribute('data-hover', !!f)),
    m.on('error', (error) => {
      // Tiles are fetched again and a lost graphics device is replaced by the engine
      // itself; `unsupported` means that it has given up.
      if (error.code === 'gpu') mapState.set({ loaded: false });
      if (error.code === 'unsupported') mapState.set({ error });
    }),
    settings.subscribe(() => m.setLanguage(settings.get().language)),
    world.follow?.(m) ?? (() => {}),
  ];
  alive = { map: m, off };
}
/** What a press on the other world in the sky does. */
let pressed: (() => void) | null = null;
export const onWorldPressed = (f: (() => void) | null) => void (pressed = f);

/** Loads the engine and creates the first map. A map that is there already goes. */
export function start(container: HTMLElement, world: World) {
  stop();
  const mine = round;
  const gone = () => mine !== round;
  const s = settings.get();
  auto = new AutoQuality(remembered());
  settings.set({ profile: auto.learnt.profile });
  const asked = nav.get().camera;
  const first = world.first(Math.min(container.clientWidth, container.clientHeight));
  const [camera, area] = asked ? [asked, null] : Array.isArray(first) ? [null, first] : [first, null];
  // Searches ask for the centre before the engine is there, or when it never will be.
  cameraStore.set(camera ? { ...cameraStore.get(), ...camera } : { center: [(area![0] + area![2]) / 2, (area![1] + area![3]) / 2], zoom: Math.log2(360 / (area![2] - area![0])), bearing: 0, pitch: 0 });
  at = world;
  mapState.set({ world: world.id });
  (async () => {
    const { createMap } = await import('@jafari/maps');
    if (gone()) return;
    const m = await createMap({
      container,
      baseUrl: '',
      dataset: world.dataset,
      // Ours stays in view above the sheet on a phone.
      attribution: false,
      style: world.style(),
      profile: auto!.learnt.profile,
      language: s.language,
      ...camera,
    });
    if (gone()) return m.destroy();
    if (area) m.fitBounds(area, { padding: framing(32) });
    world.set(m);
    if (!asked && camera) m.jumpTo(camera);
    cameraStore.set(m.camera());
    attach(m, world, container);
    mapState.set({ map: m, error: null });
    // `load` waits for everything that moves, also for the layers over the map, and those may come one after another.
    // The map itself is there when its tiles are and no more of them come.
    let [tiles, same, since] = [0, 0, 0];
    const drawn = setInterval(() => {
      const n = m.stats().tiles;
      same = n > 0 && n === tiles ? same + 1 : 0;
      tiles = n;
      if (n > 0 && !since) since = performance.now();
      // On a slow computer tiles may come one by one for long: an unfinished map is better than none.
      if (same >= 2 || (since && performance.now() - since > 3000)) mapState.set({ loaded: true });
      if (mapState.get().loaded) clearInterval(drawn);
    }, 250);
    alive!.off.push(() => clearInterval(drawn));
  })().catch((e: unknown) => {
    if (gone()) return;
    const code = (e as Partial<MapError> | null)?.code;
    console.error('The map did not start:', e);
    mapState.set({ error: { code: code ?? 'unsupported', message: e instanceof Error ? e.message : String(e) } });
  });
}

export function stop() {
  round += 1;
  passage = null;
  at = null;
  alive?.off.forEach((f) => f());
  const map = alive?.map;
  alive = null;
  mapState.set({ map: null, going: false, loaded: false, error: null });
  map?.destroy();
}

/**
 * From the world on the screen to another one without a break. Resolves to `false` when it was called back on the way, and rejects when the
 * other map could not be made: then the old one stays.
 */
export async function travel(container: HTMLElement, world: World): Promise<boolean> {
  const from = alive!;
  const mine = round;
  const first = world.first(Math.min(container.clientWidth, container.clientHeight));
  // An area is looked at from the height that shows it whole.
  const camera = nav.get().camera ?? (Array.isArray(first) ? { center: [(first[0] + first[2]) / 2, (first[1] + first[3]) / 2] as LngLat, zoom: Math.max(1, Math.log2(360 / (first[2] - first[0]))), bearing: 0, pitch: 0 } : first);
  passage = from.map.travelTo({ dataset: world.dataset, camera, options: { style: world.style(), attribution: false }, prepare: (m) => world.set(m) });
  mapState.set({ going: true });
  try {
    const m = await passage.done;
    if (mine !== round) return m?.destroy(), false;
    passage = null;
    if (!m) return false;
    at = world;
    from.off.forEach((f) => f());
    attach(m, world, container);
    cameraStore.set(m.camera());
    mapState.set({ map: m, world: world.id, loaded: true, error: null, going: false });
    refine({ camera: m.camera() });
    return true;
  } finally {
    if (mine === round) {
      passage = null;
      // Called back, or the other map was not made: the address says so before anybody asks to go there again.
      if (at !== world && nav.get().body === world.id) toBody(at!.id);
      mapState.set({ going: false });
    }
  }
}
/** The same way back, from where it is now. */
export const turnBack = () => passage?.back();

/** What lies over the upper edge: the islands, or on a phone the credit, two lines of it. */
const dock = () => (isPhone() ? 40 : 76);

/** Is the point on the part of the map that no panel covers? */
export function visible(map: JafariMap, p: LngLat, area: DOMRect): boolean {
  const [x, y] = map.project(p);
  const m = 48;
  return (
    x > covered.left + m &&
    x < area.width - covered.right - m &&
    y > covered.top + dock() + m &&
    y < area.height - covered.bottom - m
  );
}

/** Room around what must be seen whole: clear of the sheet, the islands and the zoom buttons. */
export const framing = (p: number) => ({
  top: covered.top + p + dock(),
  left: covered.left + p,
  // A sheet on the right lies over the buttons.
  right: covered.right + p + (isPhone() || covered.right ? 0 : 56),
  bottom: covered.bottom + p,
});

/** The middle of what the sheet leaves free, from the middle of the map, px. */
const shift = () => [(covered.left - covered.right) / 2, (covered.top - covered.bottom) / 2] as const;

/** The same for a body whose maps are not all Mercator, features/planet. */
export const covering = shift;

/** Flies so that the point stands in the middle of the free part. */
export function fly(p: LngLat, zoom: number) {
  const { map } = mapState.get();
  if (!map) return;
  map.flyTo({ center: centreFor(p, zoom, map.camera().bearing, shift()), zoom });
}

/** The same without the arc of a flight: for a position that comes every second. */
export function glide(p: LngLat, zoom?: number) {
  const { map } = mapState.get();
  if (!map) return;
  const c = map.camera();
  const z = zoom ?? c.zoom;
  map.easeTo({ center: centreFor(p, z, c.bearing, shift()), zoom: z }, 700);
}

/** What the middle of the free part shows. */
export function freeCentre(): LngLat {
  const { map } = mapState.get();
  const a = mapArea();
  const [dx, dy] = shift();
  const p = map?.unproject([a.width / 2 + dx, a.height / 2 + dy]);
  return p?.every(Number.isFinite) ? p : cameraStore.get().center;
}

export const mapArea = () => document.getElementById('map')?.getBoundingClientRect() ?? new DOMRect(0, 0, innerWidth, innerHeight);

/** Brings a point into view and moves nothing if it already is. */
export function reveal(p: LngLat, o: { zoom?: number; bbox?: Bounds | null; force?: boolean } = {}) {
  const { map } = mapState.get();
  if (!map) return;
  const c = map.camera();
  // While the map moves, what is on the screen now says nothing about where it stops.
  if (!o.force && !map.isMoving() && c.zoom >= Math.min(o.zoom ?? 0, 13) && visible(map, p, mapArea())) return;
  // Only hidden by the sheet: slide it out, the scale is the user's.
  const [x, y] = map.project(p);
  const a = mapArea();
  if (!o.force && !map.isMoving() && c.zoom >= 13 && x >= 0 && y >= 0 && x <= a.width && y <= a.height) return fly(p, c.zoom);
  const b = o.bbox;
  if (b && (b[2] - b[0] > 0.02 || b[3] - b[1] > 0.02)) map.fitBounds(b, { padding: framing(32), maxZoom: 16 });
  else fly(p, Math.max(c.zoom, o.zoom ?? 16));
}

/** Bounds of what the user sees, without the covered part. */
export function viewBounds(): Bounds | null {
  const { map } = mapState.get();
  if (!map) return null;
  const a = mapArea();
  const [l, t, r, b] = [covered.left, covered.top + dock(), a.width - covered.right, a.height - covered.bottom];
  const pts = ([[l, t], [r, t], [r, b], [l, b]] as [number, number][]).map((p) => map.unproject(p)).filter((p) => p.every(Number.isFinite));
  if (pts.length < 4) return null;
  return seen(pts, map.camera().center);
}

export const inView = (p: LngLat) => {
  const b = viewBounds();
  return !!b && inBounds(p, b);
};

export function useOverlay(id: string, overlay: Overlay | null) {
  const map = useMap();
  useEffect(() => {
    map?.setOverlay(id, overlay);
  }, [map, id, overlay]);
  useEffect(() => () => map?.setOverlay(id, null), [map, id]);
}

export interface PinSpec {
  key: string;
  position: LngLat;
  label: string;
  kind: 'pin' | 'dot' | 'vertex' | 'me' | 'place' | 'track';
  text?: string;
  /** What stands there, in the head of a `pin`. */
  icon?: LucideIcon;
  color?: string;
  active?: boolean;
  onClick?(): void;
  onDragEnd?(p: LngLat): void;
}

/** HTML markers. Elements are rebuilt only when the set or its look changes. */
export function usePins(pins: readonly PinSpec[]) {
  const map = useMap();
  const latest = useRef(pins);
  latest.current = pins;
  const signature = JSON.stringify(pins.map((p) => [p.key, p.position, p.label, p.kind, p.text, p.icon?.displayName, p.color, p.active, !!p.onClick, !!p.onDragEnd]));
  useEffect(() => {
    if (!map) return;
    const icons: Root[] = [];
    const markers = latest.current.map((spec) => {
      const find = () => latest.current.find((p) => p.key === spec.key);
      const el = document.createElement(spec.onClick || spec.onDragEnd ? 'button' : 'div');
      el.className = `pin pin--${spec.kind}`;
      if (el instanceof HTMLButtonElement) el.type = 'button';
      else el.setAttribute('role', 'img');
      // Results are in the list beside the map as well: fifty stops for Tab help nobody.
      if (spec.kind === 'dot') el.tabIndex = -1;
      if (spec.active) el.dataset.active = '';
      if (spec.color) el.style.setProperty('--pin', spec.color);
      el.setAttribute('aria-label', spec.label);
      if (spec.onClick) el.dataset.tip = spec.label;
      // Keyboard focus only: a press on a marker must not move the map under the finger.
      el.addEventListener('focus', () => el.matches(':focus-visible') && reveal(find()?.position ?? spec.position));
      const body = el.appendChild(document.createElement('span'));
      if (spec.icon && !spec.text) {
        const root = createRoot(body);
        root.render(createElement(spec.icon, { size: 18, strokeWidth: 2.25, 'aria-hidden': true }));
        icons.push(root);
      } else body.textContent = spec.text ?? '';
      if (spec.onClick)
        el.addEventListener('click', (e) => {
          e.stopPropagation();
          find()?.onClick?.();
        });
      return map.addMarker({
        position: spec.position,
        element: el,
        anchor: spec.kind === 'pin' ? 'bottom' : 'center',
        draggable: !!spec.onDragEnd,
        onDragEnd: (p) => find()?.onDragEnd?.(p),
      });
    });
    return () => {
      markers.forEach((m) => m.remove());
      // Not while React is drawing: it refuses that.
      if (icons.length) queueMicrotask(() => icons.forEach((r) => r.unmount()));
    };
  }, [map, signature]);
}

/** Overlay colours come from the tokens: the engine takes hex only. */
export function useMapColors() {
  const theme = useTheme();
  return useMemo(() => {
    const css = getComputedStyle(document.documentElement);
    const hex = (name: string) => css.getPropertyValue(name).trim();
    return {
      route: hex('--jm-route'),
      routeAlt: hex('--jm-route-alt'),
      measure: hex('--jm-measure'),
      casing: hex('--jf-bg'),
      surface: hex('--jf-surface'),
      track: hex('--jf-border-strong'),
      text: hex('--jf-text'),
    };
  }, [theme]);
}
