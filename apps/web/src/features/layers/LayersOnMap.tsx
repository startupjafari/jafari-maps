import type { JafariMap, MapPointerEvent, OverlayHit } from '@jafari/maps';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { num } from '../../i18n/plural';
import type { Dict } from '../../i18n/ru';
import { type CatalogLayer, type LayerMarks, type Mark, isBase, nameOf } from '../../lib/catalog';
import { SINGLE_ZOOM } from '../../lib/grid';
import { go, useNav } from '../../lib/nav';
import { markTitle } from '../../lib/thingName';
import { useTheme } from '../../lib/settings';
import { useMap, useMapClick, useMapColors, useOverlay } from '../../map/controller';
import { OPENS } from '../object/subject';
import { classOpacity, draw, type Drawn } from './draw';
import { StatisticsOnMap } from '../statistics/StatisticsOnMap';
import { ForecastPicture } from '../weather/ForecastPicture';
import { isForecast, isNearFuture, useForecasts } from '../weather/store';
import { useMarkLoader, useMarks } from './marks';
import { openGroup, openMark, openObject } from './pick';
import { PictureOnMap } from './PictureOnMap';
import { asDrawn, asRing, type Card, cardOf, drawRings, gather, type Grid, type Look, type Ring, ringLayers, sharesOf, type Single, singlesOf, type Slice, slices, together } from './rings';
import { followCatalog, isOn, opacityOf, useCatalog, useOpacities } from './store';

interface Shown {
  layer: CatalogLayer;
  marks: LayerMarks;
  drawn: Drawn;
}
/** What each overlay of ours shows now, for the pointer. */
const onMap = new Map<string, Shown>();
/** Marks of all layers in one overlay: the rings, then the lone ones. */
let ringed: { rings: readonly Ring[]; singles: readonly Single[]; layers: readonly CatalogLayer[]; look: Look } | null = null;
const RINGS = 'cat/*/rings';
const PARTS = ['areas', 'edges', 'lines', 'points'] as const;
const overlayId = (id: string, part: (typeof PARTS)[number]) => `cat/${id}/${part}`;

interface Found {
  name: string | Card;
  open(): void;
  /** Points lie over everything; lines and areas give way to the places of the map. */
  above: boolean;
}

const ofMark = (l: CatalogLayer, m: Mark, lang: 'kk' | 'ru' | 'en', t: Dict): Found => ({ name: markTitle(m, l, lang, t).title || nameOf(l.names, lang, l.id), open: () => openMark(l, m), above: true });

function find(hits: readonly OverlayHit[], lang: 'kk' | 'ru' | 'en', t: Dict): Found | null {
  for (const h of hits) {
    if (h.overlay === RINGS) {
      if (!ringed) continue;
      const { rings, singles, layers, look } = ringed;
      const members = h.members.length ? h.members : [h.index ?? -1];
      const one = members.length === 1 ? singles[members[0]! - rings.length] : undefined;
      const layer = one && layers.find((l) => l.id === one.layer);
      if (layer) return ofMark(layer, one.mark, lang, t);
      const found = together(members.flatMap((i) => rings[i] ?? (singles[i - rings.length] ? asRing(singles[i - rings.length]!) : [])));
      if (!found) continue;
      const whole = members.length === 1 ? rings[members[0]!]?.one : undefined;
      const of = whole && layers.find((l) => l.id === whole.layer);
      return { name: cardOf(found.n, asDrawn(slices(found.parts, layers, look.theme), look.theme), words(layers, found.n, lang, t)), open: () => (of ? openMark(of, whole!.mark) : openGroup(found)), above: true };
    }
    const [ours, id = '', part] = h.overlay.split('/');
    const s = ours === 'cat' ? onMap.get(id) : undefined;
    if (!s || h.index === null) continue;
    const title = nameOf(s.layer.names, lang, s.layer.id);
    if (part === 'points') {
      const m = s.marks.marks[h.index];
      if (m) return ofMark(s.layer, m, lang, t);
    } else {
      const i = part === 'lines' ? s.drawn.lineOf[h.index] : part === 'areas' ? s.drawn.areaOf[h.index] : undefined;
      const x = i === undefined ? undefined : s.marks.shapes[i];
      if (x?.id) return { name: x.name || title, open: () => openObject(s.layer, x.id), above: false };
    }
  }
  return null;
}

function words(layers: readonly CatalogLayer[], n: number, lang: 'kk' | 'ru' | 'en', t: Dict): Parameters<typeof cardOf>[2] {
  const total = t.catalog.total(n);
  const [one] = layers;
  return {
    // With several layers their names are in the rows.
    title: layers.length === 1 && one ? `${nameOf(one.names, lang, one.id)}: ${total}` : total,
    other: t.catalog.other,
    number: (v) => num(lang, v),
    more: t.catalog.moreKinds,
    name: (s: Slice) => {
      const l = layers.find((x) => x.id === s.layer);
      const names = s.category ? l?.categories.find((c) => c.id === s.category)?.names : l?.names;
      return nameOf(names ?? {}, lang, s.category ?? s.layer ?? '');
    },
  };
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

  const on = list.filter((l) => !isBase(l) && isOn(l, choices));
  const { rings, singles } = useGathered(shown);
  useRings(rings, singles, ringLayers(on, shown, () => true), opacities);

  return on
    .map((l) => {
      const look = { layer: l, opacity: opacityOf(l, opacities) };
      if (l.statistics) return <StatisticsOnMap key={l.id} {...look} />;
      if (isForecast(l)) return <ForecastPicture key={l.id} {...look} />;
      // The night of the map would put out what shines at night: there its colours are added once more.
      if (isNearFuture(l)) return [<PictureOnMap key={l.id} {...look} />, <PictureOnMap key={`${l.id}/night`} {...look} id={`cat/${l.id}/night`} order={1} light="night" />];
      if (l.geometry === 'raster') return <PictureOnMap key={l.id} {...look} />;
      return <MarksOnMap key={l.id} {...look} marks={shown[l.id]} />;
    });
}

/** Marks of all layers on one grid are gathered together. While one zoom follows another there may be two grids. */
function useGathered(shown: Readonly<Record<string, LayerMarks>>) {
  return useMemo(() => {
    const grids = new Map<string, { grid: Grid; layers: Record<string, LayerMarks['marks']> }>();
    for (const [id, m] of Object.entries(shown)) {
      // Nearer every object stands by itself, draw.ts.
      if (!m.grid || m.grid.zoom >= SINGLE_ZOOM) continue;
      const key = `${m.grid.zoom} ${m.grid.among}`;
      const g = grids.get(key) ?? { grid: m.grid, layers: {} };
      grids.set(key, g);
      g.layers[id] = m.marks;
    }
    const all = [...grids.values()].map((g) => {
      const { rings, lone } = gather(g.layers, g.grid);
      return { rings, singles: singlesOf(g.layers, lone) };
    });
    return { rings: all.flatMap((g) => g.rings), singles: all.flatMap((g) => g.singles) };
  }, [shown]);
}

function useRings(rings: readonly Ring[], loaded: readonly Single[], layers: readonly CatalogLayer[], opacities: Parameters<typeof opacityOf>[1]) {
  const map = useMap();
  const theme = useTheme();
  const { surface, track, text, casing } = useMapColors();
  const { most, shares } = sharesOf(layers.map((l) => opacityOf(l, opacities)));
  // The catalogue comes anew every minute; the drawing changes with the looks and the objects only.
  const looks = JSON.stringify([layers.map((l) => [l.id, l.color, l.icon, l.categories.map((c) => [c.id, c.color])]), shares]);
  const { overlay, look, singles } = useMemo(() => {
    // A layer that has just been turned off is gone at once.
    const singles = loaded.filter((s) => layers.some((l) => l.id === s.layer));
    const look: Look = { theme, surface, track, text, casing };
    const share = new Map(layers.map((l, i) => [l.id, shares[i]!]));
    return { look, singles, overlay: drawRings(rings, singles, layers, look, (id) => share.get(id) ?? 1) };
  }, [rings, loaded, looks, theme, surface, track, text, casing]);
  useOverlay(RINGS, overlay);
  useEffect(() => {
    if (overlay) map?.setOverlayOpacity(RINGS, most);
  }, [map, overlay, most]);
  useEffect(() => {
    ringed = overlay ? { rings, singles, layers, look } : null;
    return () => void (ringed = null);
  });
}

function MarksOnMap({ layer, marks, opacity }: { layer: CatalogLayer; marks: LayerMarks | undefined; opacity: number }) {
  const map = useMap();
  const { casing } = useMapColors();
  // The catalogue comes anew every minute; the drawing changes with the objects only.
  const look = JSON.stringify([layer.color, layer.icon, layer.categories.map((c) => c.color)]);
  const drawn = useMemo(() => (marks ? draw(layer, marks, casing) : null), [look, marks, casing]);
  useOverlay(overlayId(layer.id, 'areas'), drawn?.areas ?? null);
  useOverlay(overlayId(layer.id, 'edges'), drawn?.edges ?? null);
  useOverlay(overlayId(layer.id, 'lines'), drawn?.lines ?? null);
  useOverlay(overlayId(layer.id, 'points'), drawn?.points ?? null);
  useEffect(() => {
    for (const part of PARTS) if (drawn?.[part]) map?.setOverlayOpacity(overlayId(layer.id, part), opacity);
  }, [map, layer.id, drawn, opacity]);
  useEffect(() => {
    if (drawn && marks) onMap.set(layer.id, { layer, marks, drawn });
    return () => void onMap.delete(layer.id);
  }, [layer, marks, drawn]);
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

function cardBody({ title, rows, more }: Card): HTMLElement[] {
  const make = (tag: string, text = '', className = '') => Object.assign(document.createElement(tag), { textContent: text, className });
  const list = make('ul');
  for (const r of rows) {
    const dot = make('i');
    dot.style.background = r.color;
    const row = make('li');
    row.append(dot, make('span', r.name, 'ring-card__name'), make('span', r.count, 'jm-num'), make('span', r.share, 'jm-num muted'));
    list.append(row);
  }
  return [make('strong', title, 'jm-num'), list, ...(more ? [make('span', more, 'muted')] : [])];
}

/** One name for the whole map: several parts may have something under one mouse, and the one that lies highest is named. */
let sign: { el: HTMLElement; users: number; owner: object | null; rank: number } | null = null;

/** Marks have no labels: the name of the one under the mouse. A finger opens the card at once. `rank`: events lie over marks, marks over
 *  coloured cells. */
export function useHoverName(map: JafariMap | null, nameAt: (p: [number, number]) => string | Card | null, any = () => onMap.size > 0, drawn?: unknown, rank = 1) {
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
    if (!sign) {
      const tip = document.createElement('div');
      tip.className = 'jm-tip';
      tip.popover = 'manual';
      tip.setAttribute('aria-hidden', 'true');
      el.append(tip);
      sign = { el: tip, users: 0, owner: null, rank: 0 };
    }
    const one = sign;
    const tip = one.el;
    one.users += 1;
    const me = {};
    let timer: ReturnType<typeof setTimeout> | undefined;
    const hide = () => {
      clearTimeout(timer);
      if (one.owner !== me) return;
      one.owner = null;
      if (tip.matches(':popover-open')) tip.hidePopover();
    };
    const move = (e: PointerEvent) => {
      hide();
      if (e.pointerType !== 'mouse' || e.buttons || !some.current()) return;
      const say = () => {
        // Another thing may lie over the map here by now: a pin, a button, the veil of a map that is not drawn yet.
        const top = document.elementFromPoint(e.clientX, e.clientY);
        // The veil goes by itself, and nothing tells of it.
        if (top?.closest('.veil')) return void (timer = setTimeout(say, 200));
        if (!top || !el.contains(top) || top.closest('.pin')) return;
        const box = el.getBoundingClientRect();
        const name = fn.current([e.clientX - box.left, e.clientY - box.top]);
        if (!name || (one.owner && one.owner !== me && one.rank > rank)) return;
        one.owner = me;
        one.rank = rank;
        const plain = typeof name === 'string';
        tip.classList.toggle('ring-card', !plain);
        if (plain) tip.textContent = name.length > 80 ? `${name.slice(0, 79)}…` : name;
        else tip.replaceChildren(...cardBody(name));
        if (!tip.matches(':popover-open')) tip.showPopover();
        const r = tip.getBoundingClientRect();
        tip.style.left = `${Math.max(8, Math.min(innerWidth - r.width - 8, e.clientX - r.width / 2))}px`;
        // The card stays off the ring it tells about.
        const off = plain ? 18 : 44;
        tip.style.top = `${e.clientY - r.height - off > 4 ? e.clientY - r.height - off : e.clientY + off}px`;
      };
      timer = setTimeout(say, 90);
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerdown', hide);
    el.addEventListener('pointerleave', hide);
    look.current = () => {
      // A name stays; a number of the weather (`rank` below 0) may be another one by now.
      if (resting && (one.owner !== me || rank < 0)) move(resting);
    };
    const off = [map.on('move', hide), map.on('moveend', () => look.current()), map.on('load', () => look.current())];
    return () => {
      look.current = () => {};
      hide();
      for (const f of off) f();
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerdown', hide);
      el.removeEventListener('pointerleave', hide);
      if (--one.users) return;
      tip.remove();
      sign = null;
    };
  }, [map]);
}
