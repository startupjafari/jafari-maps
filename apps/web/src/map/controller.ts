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
} from '@jafari/maps';
import type { LucideIcon } from 'lucide-react';
import { createElement, useEffect, useMemo, useRef } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { centreFor, inBounds, seen } from '../lib/geo';
import { frameOf } from '../lib/world';
import { isPhone } from '../lib/media';
import { nav, refine } from '../lib/nav';
import { resolved, settings, useTheme } from '../lib/settings';
import { createStore, useStore } from '../lib/store';
import { earthAt } from './earth';
import { AutoQuality, remembered, watchQuality } from './quality';

interface MapState {
  map: JafariMap | null;
  /** The first complete picture is on the screen. */
  loaded: boolean;
  error: MapError | null;
}
export const mapState = createStore<MapState>({ map: null, loaded: false, error: null });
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
}

interface Handlers {
  click(e: MapPointerEvent): void;
  contextmenu(e: MapPointerEvent): void;
}

/** A map of another body: what is said here takes the place of all that is of the Earth. */
export interface OtherBody {
  /** Where it opens when the address does not say. */
  camera: Camera;
  style: MapStyle;
  set(map: JafariMap): void;
}

/** Loads the engine and creates the map. Returns the teardown. */
export function mount(container: HTMLElement, dataset: DatasetInfo, handlers: Handlers, home: Bounds = frameOf(dataset), other?: OtherBody): () => void {
  let gone = false;
  let map: JafariMap | null = null;
  const off: (() => void)[] = [];
  const s = settings.get();
  const auto = new AutoQuality(remembered());
  settings.set({ profile: auto.learnt.profile });
  const start = nav.get().camera;
  // Searches ask for the centre before the engine is there, or when it never will be.
  const [west, south, east, north] = home;
  const earth = other ? (start ? null : other.camera) : !start && east - west >= 359 ? earthAt(Math.min(container.clientWidth, container.clientHeight)) : null;
  cameraStore.set(start ? { ...cameraStore.get(), ...start } : earth ?? { center: [(west + east) / 2, (south + north) / 2], zoom: Math.log2(360 / (east - west)), bearing: 0, pitch: 0 });
  (async () => {
    const { createMap } = await import('@jafari/maps');
    if (gone) return;
    const m = await createMap({
      container,
      baseUrl: '',
      dataset,
      // Ours stays in view above the sheet on a phone.
      attribution: false,
      style: other?.style ?? resolved.get().style,
      profile: auto.learnt.profile,
      language: s.language,
      ...(start ?? earth ?? {}),
    });
    if (gone) return m.destroy();
    map = m;
    if (!start && !earth) m.fitBounds(home, { padding: framing(32) });
    if (other) other.set(m);
    else {
      m.setBuildings3d(true);
      m.setDisputedBorders('dashed');
      // Always the Earth itself: closer to the ground the engine makes it flat.
      m.setProjection('globe');
    }
    if (earth) m.jumpTo(earth);
    if (dataset.terrain && !other) m.setRelief({ shading: true, contours: true, surface: true, slopes: true });
    cameraStore.set(m.camera());
    off.push(
      watchQuality(m, auto),
      m.on('move', (c) => cameraStore.set(c)),
      m.on('moveend', (c) => {
        cameraStore.set(c);
        refine({ camera: c });
      }),
      m.on('load', () => mapState.set({ loaded: true })),
      m.on('idle', () => mapState.set({ loaded: true })),
      m.on('click', (e) => {
        if (!clickHandlers.some((h) => h(e))) handlers.click(e);
      }),
      m.on('contextmenu', (e) => handlers.contextmenu(e)),
      m.on('hover', (f) => container.toggleAttribute('data-hover', !!f)),
      m.on('error', (error) => {
        // Tiles are fetched again and a lost graphics device is replaced by the engine
        // itself; `unsupported` means that it has given up.
        if (error.code === 'gpu') mapState.set({ loaded: false });
        if (error.code === 'unsupported') mapState.set({ error });
      }),
      settings.subscribe(() => m.setLanguage(settings.get().language)),
      other ? () => {} : resolved.subscribe(() => m.setStyle(resolved.get().style)),
    );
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
    off.push(() => clearInterval(drawn));
  })().catch((e: unknown) => {
    if (gone) return;
    const code = (e as Partial<MapError> | null)?.code;
    console.error('The map did not start:', e);
    mapState.set({ error: { code: code ?? 'unsupported', message: e instanceof Error ? e.message : String(e) } });
  });
  return () => {
    gone = true;
    off.forEach((f) => f());
    mapState.set({ map: null, loaded: false, error: null });
    map?.destroy();
  };
}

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
