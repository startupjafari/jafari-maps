import type { Overlay } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { num } from '../../i18n/plural';
import type { CatalogLayer } from '../../lib/catalog';
import { useNav } from '../../lib/nav';
import { useTheme } from '../../lib/settings';
import { useMap, useMapClick, useMapColors, useOverlay, usePins } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { textOn } from '../layers/paint';
import { openGroup } from '../layers/pick';
import { asDrawn, asRing, cardOf, drawRings, gather, type Look, singlesOf, slices, together } from '../layers/rings';
import { asMarks, type EventMarks, type EventSource, type Happening, LEVELS, type Level } from './model';
import { KIND_ICONS, useTitle } from './parts';
import { command, showEvent, useCommand, useWords } from './store';

const ID = 'command/events';
/** Under 12 px a sign cannot be read; there are most of these and they must not cover the rest. */
const WIDTHS: Record<Level, number> = { info: 10, warning: 22, critical: 28 };
const LAYER = 'events';

/** All events of the filter: a lone one as itself, many in one place as a ring of their levels. */
export function EventsOnMap({ marks, sources, quiet }: { marks: EventMarks | null; sources: readonly EventSource[]; quiet: boolean }) {
  const map = useMap();
  const theme = useTheme();
  const t = useT();
  const w = useWords();
  const lang = useLang();
  const { surface, track, text, casing } = useMapColors();
  const chosen = useCommand((s) => s.event);
  const spot = useCommand((s) => s.spot);
  const title = useTitle(sources);
  const layer = useMemo((): CatalogLayer => {
    const css = getComputedStyle(document.documentElement);
    const hex = (name: string) => css.getPropertyValue(name).trim();
    const colors: Record<Level, string> = { info: hex('--jf-text-secondary'), warning: hex('--jf-warning'), critical: hex('--jf-danger') };
    return {
      id: LAYER, group: '', theme: null, names: {}, origin: 'source', geometry: 'point', color: colors.info, icon: 'info', minZoom: 0, count: null, version: '', classes: [],
      categories: LEVELS.map((id) => ({ id, names: {}, count: null, color: colors[id] })),
      source: null, time: null, status: 'local', raster: null, legend: [], about: {}, nothing: {}, closed: null, statistics: false, countries: false, regions: false, sameEvent: null,
    };
  }, [theme, surface]);
  const { rings, singles, events } = useMemo(() => {
    if (!marks) return { rings: [], singles: [], events: new Map<string, Happening>() };
    const all = { [LAYER]: asMarks(marks.marks, WIDTHS) };
    const { rings, lone } = gather(all, marks.grid);
    const rank = (level: string | null) => LEVELS.indexOf(level as Level);
    // What matters more lies above.
    const singles = singlesOf(all, lone).sort((a, b) => rank(a.mark.category) - rank(b.mark.category));
    return { rings, singles, events: new Map(marks.marks.flatMap((m) => (m.event ? [[m.event.id, m.event] as const] : []))) };
  }, [marks]);
  const look = useMemo((): Look => ({ theme, surface, track, text, casing }), [theme, surface, track, text, casing]);
  const overlay = useMemo((): Overlay | null => {
    const drawn = quiet ? null : drawRings(rings, singles, [layer], look, () => 1);
    if (!drawn) return null;
    const sign = (id: string | null) => KIND_ICONS[events.get(id ?? '')?.kind ?? 'internal'][1];
    return { ...drawn, icons: [...rings.map(() => ''), ...singles.map((s) => sign(s.mark.id))], order: 42 };
  }, [rings, singles, events, layer, look, quiet]);
  useOverlay(ID, overlay);
  // By itself: among many it is inside of a ring.
  useOverlay(
    'command/chosen',
    useMemo((): Overlay | null => {
      if (!chosen || quiet) return null;
      const color = layer.categories[LEVELS.indexOf(chosen.level)]!.color ?? layer.color;
      return { type: 'points', coordinates: [chosen.position, chosen.position], widths: [46, 34], color, colors: [text, color], icons: ['', KIND_ICONS[chosen.kind][1]], textColors: [text, textOn(color)], order: 43, outline: { color: casing, width: 2 } };
    }, [chosen, layer, text, casing, quiet]),
  );
  usePins(spot ? [{ key: 'spot', position: spot.position, kind: 'pin', label: spot.name }] : []);
  useEffect(() => () => command.set({ spot: null }), []);

  const find = (p: readonly [number, number], radius = 3) => {
    const hit = map?.queryOverlays([p[0], p[1]], radius).find((h) => h.overlay === ID);
    if (!hit) return null;
    const members = hit.members.length ? hit.members : [hit.index ?? -1];
    const one = members.length === 1 ? singles[members[0]! - rings.length] : undefined;
    const event = one && events.get(one.mark.id ?? '');
    if (event) return { event };
    const ring = together(members.flatMap((i) => rings[i] ?? (singles[i - rings.length] ? asRing(singles[i - rings.length]!) : [])));
    return ring && { ring };
  };
  const panel = useNav((n) => n.panel);
  // The points of a route and of a line are set by presses anywhere.
  useMapClick(panel === 'route' || panel === 'measure' ? null : (e) => {
    const found = find(e.point);
    if (found?.event) showEvent(found.event);
    else if (found?.ring) openGroup(found.ring);
    // Beside an event the map answers as always: a house, a place, a layer.
    return !!found;
  });
  useHoverName(map, (p) => {
    const found = find(p);
    if (!found) return null;
    if (found.event) return title(found.event);
    return cardOf(found.ring.n, asDrawn(slices(found.ring.parts, [layer], theme), theme), { title: w.total(found.ring.n), other: t.catalog.other, number: (v) => num(lang, v), more: t.catalog.moreKinds, name: (s) => w.levels[(s.category ?? 'info') as Level] });
  }, () => !!overlay, overlay, 2);
  return null;
}
