import type { JafariMap, LngLat, MapPointerEvent, OverlayHit } from '@jafari/maps';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import type { Dict } from '../../i18n/ru';
import { type CatalogLayer, type LayerMarks, imageUrl, isBase, nameOf } from '../../lib/catalog';
import { go, useNav } from '../../lib/nav';
import { markTitle } from '../../lib/thingName';
import { useMap, useMapClick, useMapColors, useOverlay } from '../../map/controller';
import { useForecasts, useForecastTime } from '../forecast/store';
import { OPENS } from '../object/subject';
import { classOpacity, draw, type Drawn } from './draw';
import { StatisticsOnMap } from '../statistics/StatisticsOnMap';
import { useMarkLoader, useMarks } from './marks';
import { openMark, openObject } from './pick';
import { spread } from './spread';
import { followCatalog, isOn, opacityOf, useCatalog, useOpacities } from './store';

interface Shown {
  layer: CatalogLayer;
  marks: LayerMarks;
  drawn: Drawn;
}
/** What each overlay of ours shows now, for the pointer. */
const onMap = new Map<string, Shown>();
const PARTS = ['areas', 'edges', 'lines', 'points0', 'points1'] as const;
const overlayId = (id: string, part: (typeof PARTS)[number]) => `cat/${id}/${part}`;

interface Found {
  name: string;
  open(): void;
  /** Points lie over everything; lines and areas give way to the places of the map. */
  above: boolean;
}

function find(hits: readonly OverlayHit[], lang: 'kk' | 'ru' | 'en', t: Dict): Found | null {
  for (const h of hits) {
    const [ours, id = '', part] = h.overlay.split('/');
    const s = ours === 'cat' ? onMap.get(id) : undefined;
    if (!s || h.index === null) continue;
    const title = nameOf(s.layer.names, lang, s.layer.id);
    if (part?.startsWith('points')) {
      const m = s.marks.marks[s.drawn.points[Number(part.slice(6))]?.of[h.index] ?? -1];
      if (m) return { name: m.n > 1 ? `${title}. ${t.catalog.group(m.n)}` : markTitle(m, s.layer, lang, t).title || title, open: () => openMark(s.layer, m), above: true };
    } else {
      const i = part === 'lines' ? s.drawn.lineOf[h.index] : part === 'areas' ? s.drawn.areaOf[h.index] : undefined;
      const x = i === undefined ? undefined : s.marks.shapes[i];
      if (x?.id) return { name: x.name || title, open: () => openObject(s.layer, x.id), above: false };
    }
  }
  return null;
}

/** Thematic layers on the map, whatever sheet is open. */
export function LayersOnMap() {
  const map = useMap();
  const t = useT();
  const lang = useLang();
  const choices = useNav((n) => n.layers);
  const active = Object.keys(choices).length > 0;
  useEffect(() => (active ? followCatalog() : undefined), [active]);
  useMarkLoader();
  const catalog = useCatalog((s) => s.catalog);
  const shown = useMarks((s) => s.shown);
  const opacities = useOpacities();
  const list = catalog?.layers ?? [];
  const places = usePlaces(shown);
  const forecast = useForecasts().length > 0;
  useClasses(map, classOpacity(list, choices, shown, (l) => opacityOf(l, opacities)));

  const at = (e: MapPointerEvent, radius: number) => (map ? find(map.queryOverlays(e.point, radius), lang, t) : null);
  useMapClick((e) => {
    const touch = e.originalEvent instanceof PointerEvent && e.originalEvent.pointerType === 'touch';
    const found = at(e, touch ? 12 : 4);
    // Numbers of the forecast where nothing else is.
    if (!found && forecast && !e.features.some((f) => OPENS.has(f.layer))) {
      go({ panel: 'here', here: e.lngLat });
      return true;
    }
    if (!found || (!found.above && e.features.some((f) => f.layer === 'poi' || f.layer === 'place'))) return false;
    found.open();
    return true;
  });
  useHoverName(map, (p) => (map ? (find(map.queryOverlays(p, 3), lang, t)?.name ?? null) : null), undefined, shown);

  return list
    .filter((l) => !isBase(l) && isOn(l, choices))
    .map((l) => {
      const look = { layer: l, opacity: opacityOf(l, opacities) };
      if (l.statistics) return <StatisticsOnMap key={l.id} {...look} />;
      if (l.geometry === 'raster') return <PictureOnMap key={l.id} {...look} />;
      return <MarksOnMap key={l.id} {...look} marks={shown[l.id]} at={places[l.id]} />;
    });
}

const NOWHERE = {};
/** Marks of all layers on one grid are laid out together. */
function usePlaces(shown: Readonly<Record<string, LayerMarks>>): Record<string, LngLat[]> {
  return useMemo(() => {
    const grids = new Map<string, string[]>();
    for (const [id, m] of Object.entries(shown)) if (m.grid) grids.set(JSON.stringify(m.grid), [...(grids.get(JSON.stringify(m.grid)) ?? []), id]);
    if (!grids.size) return NOWHERE;
    const out: Record<string, LngLat[]> = {};
    for (const ids of grids.values()) {
      ids.sort();
      const at = spread(ids.map((id) => shown[id]!.marks), shown[ids[0]!]!.grid!);
      ids.forEach((id, i) => (out[id] = at[i]!));
    }
    return out;
  }, [shown]);
}

function MarksOnMap({ layer, marks, at, opacity }: { layer: CatalogLayer; marks: LayerMarks | undefined; at: LngLat[] | undefined; opacity: number }) {
  const map = useMap();
  const { casing } = useMapColors();
  // The catalogue comes anew every minute; the drawing changes with the objects only.
  const look = JSON.stringify([layer.color, layer.icon, layer.categories.map((c) => c.color)]);
  const drawn = useMemo(() => (marks ? draw(layer, marks, casing, at) : null), [look, marks, at, casing]);
  useOverlay(overlayId(layer.id, 'areas'), drawn?.areas ?? null);
  useOverlay(overlayId(layer.id, 'edges'), drawn?.edges ?? null);
  useOverlay(overlayId(layer.id, 'lines'), drawn?.lines ?? null);
  useOverlay(overlayId(layer.id, 'points0'), drawn?.points[0]?.overlay ?? null);
  useOverlay(overlayId(layer.id, 'points1'), drawn?.points[1]?.overlay ?? null);
  useEffect(() => {
    const has = { areas: drawn?.areas, edges: drawn?.edges, lines: drawn?.lines, points0: drawn?.points[0], points1: drawn?.points[1] };
    for (const part of PARTS) if (has[part]) map?.setOverlayOpacity(overlayId(layer.id, part), opacity);
  }, [map, layer.id, drawn, opacity]);
  useEffect(() => {
    if (drawn && marks) onMap.set(layer.id, { layer, marks, drawn });
    return () => void onMap.delete(layer.id);
  }, [layer, marks, drawn]);
  return null;
}

function PictureOnMap({ layer, opacity }: { layer: CatalogLayer; opacity: number }) {
  const map = useMap();
  const r = layer.raster;
  const at = useForecastTime(layer)?.at ?? null;
  const id = `cat/${layer.id}`;
  // A part of the picture is there closer than the rest: outside it has nothing at those zooms.
  const closer = useMarks((s) => {
    const v = s.view?.bbox;
    const b = r?.detail?.bbox;
    return !!v && !!b && v[0] >= b[0] && v[1] >= b[1] && v[2] <= b[2] && v[3] <= b[3];
  });
  useEffect(() => {
    const part = closer ? r?.detail : null;
    if (r) map?.setImageOverlay(id, { url: imageUrl(layer, at), minZoom: r.minZoom, maxZoom: part?.maxZoom ?? r.maxZoom, bounds: part?.bbox ?? r.bbox, opacity });
    // Another version has other addresses.
  }, [map, id, r?.version, at, closer, opacity]);
  useEffect(() => () => map?.setImageOverlay(id, null), [map, id]);
  return null;
}

let classNames: Set<string> | null = null;
/** Tells the map only what has changed. */
function useClasses(map: JafariMap | null, wanted: Record<string, number>) {
  const told = useRef<{ map: JafariMap | null; values: Record<string, number> }>({ map: null, values: {} });
  const key = JSON.stringify(wanted);
  const [round, again] = useState(0);
  useEffect(() => {
    // The library itself, which is loaded apart from the page, knows the names; an unknown one would be an error.
    if (map && !classNames) void import('@jafari/maps').then((m) => ((classNames = new Set<string>(m.CLASS_NAMES)), again((n) => n + 1)));
    if (!map || !classNames) return;
    const known = classNames;
    const old = told.current.map === map ? told.current.values : {};
    const byValue = new Map<number, string[]>();
    for (const c of new Set([...Object.keys(old), ...Object.keys(wanted)])) {
      const v = wanted[c] ?? 1;
      if ((old[c] ?? 1) !== v && known.has(c)) byValue.set(v, [...(byValue.get(v) ?? []), c]);
    }
    for (const [v, classes] of byValue) map.setClassOpacity(classes, v);
    told.current = { map, values: wanted };
  }, [map, key, round]);
}

/** Where the mouse is, even before there is a map: a mouse that rests on the veil is on the map when the veil goes. */
let resting: PointerEvent | null = null;
addEventListener('pointermove', (e) => void (resting = e), { capture: true, passive: true });
// A press opens what is there: its name is not needed any more.
addEventListener('pointerdown', () => void (resting = null), true);
document.documentElement.addEventListener('pointerleave', () => void (resting = null));

/** Marks have no labels: the name of the one under the mouse. A finger opens the card at once. */
export function useHoverName(map: JafariMap | null, nameAt: (p: [number, number]) => string | null, any = () => onMap.size > 0, drawn?: unknown) {
  const fn = useRef(nameAt);
  fn.current = nameAt;
  const some = useRef(any);
  some.current = any;
  const look = useRef(() => {});
  // What has just come may lie under a mouse that already rests. The overlays are drawn by effects of the children, which run first.
  useEffect(() => look.current(), [drawn]);
  useEffect(() => {
    const el = document.getElementById('map');
    if (!map || !el) return;
    const tip = document.createElement('div');
    tip.className = 'jm-tip';
    tip.popover = 'manual';
    tip.setAttribute('aria-hidden', 'true');
    el.append(tip);
    let timer: ReturnType<typeof setTimeout> | undefined;
    const hide = () => {
      clearTimeout(timer);
      if (tip.matches(':popover-open')) tip.hidePopover();
    };
    const move = (e: PointerEvent) => {
      hide();
      if (e.pointerType !== 'mouse' || e.buttons || !some.current()) return;
      timer = setTimeout(() => {
        // Another thing may lie over the map here by now: a pin, a button, the veil of a map that is not drawn yet.
        const top = document.elementFromPoint(e.clientX, e.clientY);
        if (!top || !el.contains(top) || top.closest('.pin')) return;
        const box = el.getBoundingClientRect();
        const name = fn.current([e.clientX - box.left, e.clientY - box.top]);
        if (!name) return;
        tip.textContent = name.length > 80 ? `${name.slice(0, 79)}…` : name;
        tip.showPopover();
        const r = tip.getBoundingClientRect();
        tip.style.left = `${Math.max(8, Math.min(innerWidth - r.width - 8, e.clientX - r.width / 2))}px`;
        tip.style.top = `${e.clientY - r.height - 18 > 4 ? e.clientY - r.height - 18 : e.clientY + 18}px`;
      }, 90);
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerdown', hide);
    el.addEventListener('pointerleave', hide);
    look.current = () => {
      if (resting && !tip.matches(':popover-open')) move(resting);
    };
    const off = [map.on('move', hide), map.on('moveend', () => look.current()), map.on('load', () => look.current())];
    return () => {
      look.current = () => {};
      hide();
      for (const f of off) f();
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerdown', hide);
      el.removeEventListener('pointerleave', hide);
      tip.remove();
    };
  }, [map]);
}
