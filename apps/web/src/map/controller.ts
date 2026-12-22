import type {
  Bounds,
  Camera,
  DatasetInfo,
  JafariMap,
  LngLat,
  MapError,
  MapPointerEvent,
  Overlay,
  Padding,
} from '@jafari/maps';
import { useEffect, useMemo, useRef } from 'react';
import { inBounds } from '../lib/geo';
import { nav, refine } from '../lib/nav';
import { resolvedTheme, settings, useTheme } from '../lib/settings';
import { createStore, useStore } from '../lib/store';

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

let padding: Padding = {};
export function setPadding(p: Padding) {
  padding = p;
  mapState.get().map?.setPadding(p);
}

interface Handlers {
  click(e: MapPointerEvent): void;
  contextmenu(e: MapPointerEvent): void;
}

/** Loads the engine and creates the map. Returns the teardown. */
export function mount(container: HTMLElement, dataset: DatasetInfo, handlers: Handlers): () => void {
  let gone = false;
  let map: JafariMap | null = null;
  const off: (() => void)[] = [];
  const s = settings.get();
  const start = nav.get().camera;
  // Searches ask for the centre before the engine is there, or when it never will be.
  const [west, south, east, north] = dataset.bbox;
  cameraStore.set(start ? { ...cameraStore.get(), ...start } : { center: [(west + east) / 2, (south + north) / 2], zoom: Math.log2(360 / (east - west)), bearing: 0, pitch: 0 });
  (async () => {
    const { createMap } = await import('@jafari/maps');
    if (gone) return;
    const m = await createMap({
      container,
      baseUrl: '',
      dataset,
      // Ours stays in view above the sheet on a phone.
      attribution: false,
      theme: resolvedTheme.get().theme,
      language: s.language,
      ...(start ?? {}),
    });
    if (gone) return m.destroy();
    map = m;
    m.setPadding(padding);
    if (!start) m.fitBounds(dataset.bbox);
    m.setBuildings3d(s.buildings3d);
    if (s.projection === 'globe') m.setProjection('globe');
    for (const [g, on] of Object.entries(s.groups)) if (!on) m.setGroupVisible(g as keyof typeof s.groups, false);
    cameraStore.set(m.camera());
    off.push(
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
      resolvedTheme.subscribe(() => m.setTheme(resolvedTheme.get().theme)),
    );
    mapState.set({ map: m, error: null });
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

/** Is the point on the part of the map that no panel covers? */
function visible(map: JafariMap, p: LngLat, area: DOMRect): boolean {
  const [x, y] = map.project(p);
  const m = 48;
  return (
    x > (padding.left ?? 0) + m &&
    x < area.width - (padding.right ?? 0) - m &&
    y > (padding.top ?? 0) + m &&
    y < area.height - (padding.bottom ?? 0) - m
  );
}

export const mapArea = () => document.getElementById('map')?.getBoundingClientRect() ?? new DOMRect(0, 0, innerWidth, innerHeight);

/** Brings a point into view and moves nothing if it already is. */
export function reveal(p: LngLat, o: { zoom?: number; bbox?: Bounds | null; force?: boolean } = {}) {
  const { map } = mapState.get();
  if (!map) return;
  const c = map.camera();
  // While the map moves, what is on the screen now says nothing about where it stops.
  if (!o.force && !map.isMoving() && c.zoom >= Math.min(o.zoom ?? 0, 13) && visible(map, p, mapArea())) return;
  const b = o.bbox;
  if (b && (b[2] - b[0] > 0.02 || b[3] - b[1] > 0.02)) map.fitBounds(b, { padding: 32, maxZoom: 16 });
  else map.flyTo({ center: p, zoom: Math.max(c.zoom, o.zoom ?? 16) });
}

/** Bounds of what the user sees, without the covered part. */
export function viewBounds(): Bounds | null {
  const { map } = mapState.get();
  if (!map) return null;
  const a = mapArea();
  const [l, t, r, b] = [padding.left ?? 0, padding.top ?? 0, a.width - (padding.right ?? 0), a.height - (padding.bottom ?? 0)];
  const pts = ([[l, t], [r, t], [r, b], [l, b]] as [number, number][]).map((p) => map.unproject(p)).filter((p) => p.every(Number.isFinite));
  if (pts.length < 4) return null;
  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  return [Math.max(-180, Math.min(...xs)), Math.min(...ys), Math.min(180, Math.max(...xs)), Math.max(...ys)];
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
  kind: 'pin' | 'dot' | 'vertex' | 'me' | 'place';
  text?: string;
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
  const signature = JSON.stringify(pins.map((p) => [p.key, p.position, p.label, p.kind, p.text, p.color, p.active, !!p.onClick, !!p.onDragEnd]));
  useEffect(() => {
    if (!map) return;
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
      body.textContent = spec.text ?? '';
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
    return () => markers.forEach((m) => m.remove());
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
      text: hex('--jf-text'),
    };
  }, [theme]);
}
