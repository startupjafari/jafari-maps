import type { Overlay } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import { useTheme } from '../../lib/settings';
import { useMap, useMapClick, useMapColors, useOverlay, usePins } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { textOn } from '../layers/paint';
import { type EventSource, type Happening, LEVELS, type Level } from './model';
import { KIND_ICONS, useTitle } from './parts';
import { command, openEvent, useCommand } from './store';

const ID = 'command/events';
/** Under 12 px a sign cannot be read; there are most of these and they must not cover the rest. */
const WIDTHS: Record<Level, number> = { info: 10, warning: 22, critical: 28 };

/** The events of the feed, the same and no others: what matters more is larger and lies above. */
export function EventsOnMap({ events, sources, quiet }: { events: readonly Happening[]; sources: readonly EventSource[]; quiet: boolean }) {
  const map = useMap();
  const theme = useTheme();
  const base = useMapColors();
  const chosen = useCommand((s) => s.event);
  const spot = useCommand((s) => s.spot);
  const title = useTitle(sources);
  const colors = useMemo((): Record<Level, string> => {
    const css = getComputedStyle(document.documentElement);
    const hex = (name: string) => css.getPropertyValue(name).trim();
    return { info: hex('--jf-text-secondary'), warning: hex('--jf-warning'), critical: hex('--jf-danger') };
  }, [theme, base]);
  const list = useMemo(() => {
    const rank = (e: Happening) => LEVELS.indexOf(e.level);
    const rest = events.filter((e) => e.id !== chosen?.id).reverse().sort((a, b) => rank(a) - rank(b));
    return chosen ? [...rest, chosen] : rest;
  }, [events, chosen]);
  const overlay = useMemo((): Overlay | null => {
    if (!list.length || quiet) return null;
    const color = list.map((e) => colors[e.level]);
    return {
      type: 'points',
      coordinates: list.map((e) => e.position),
      color: colors.info,
      colors: color,
      widths: list.map((e) => (e === chosen ? 34 : WIDTHS[e.level])),
      icons: list.map((e) => KIND_ICONS[e.kind][1]),
      textColors: color.map(textOn),
      order: 42,
      outline: { color: base.casing, width: 2 },
    };
  }, [list, chosen, colors, base, quiet]);
  useOverlay(ID, overlay);
  useOverlay('command/chosen', useMemo((): Overlay | null => (chosen && !quiet ? { type: 'points', coordinates: [chosen.position], width: 46, color: base.text, order: 41, outline: { color: base.casing, width: 2 } } : null), [chosen, base, quiet]));
  usePins(spot ? [{ key: 'spot', position: spot.position, kind: 'pin', label: spot.name }] : []);
  useEffect(() => () => command.set({ spot: null }), []);

  const find = (p: readonly [number, number]) => {
    const hit = map?.queryOverlays([p[0], p[1]], 3).find((h) => h.overlay === ID);
    return hit?.index == null ? undefined : list[hit.index];
  };
  useMapClick((e) => {
    const found = find(e.point);
    if (found) openEvent(found);
    // A press beside an event must not lead out of this mode to the card of a house; layers the user has switched on do open.
    return !!found || !map?.queryOverlays(e.point, 3).some((h) => h.overlay.startsWith('cat/'));
  });
  useHoverName(map, (p) => {
    const found = find(p);
    return found ? title(found) : null;
  }, () => list.length > 0 && !quiet, overlay);
  return null;
}
