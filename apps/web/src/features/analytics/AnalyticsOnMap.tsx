import type { HeatOverlay, HexOverlay, Overlay } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import { useLang } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { num } from '../../i18n/plural';
import { metresPerPixel } from '../../lib/geo';
import { go, useNav } from '../../lib/nav';
import { useTheme } from '../../lib/settings';
import { mapState, useMap, useMapClick, useMapColors, useOverlay } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { drawFlows, fitting, flowsOf, useFlowChoice } from './flows';
import { classAt, FLAT, heightsOf, RAMPS } from './model';
import { hexStore, type Shown, useHexes, useHexLoader } from './store';
import { useFlowLayer } from './useFlowLayer';
import { useScale } from './Legend';
import { valued } from './words';

/** Under the colours of territories and all marks, which must stay readable. */
const ORDER = 4;
const HEXES = 'an/hexes';
/** Not a colour of any scale: the cell of the card. */
const CHOSEN = '#f2b84b';
const FLOWS = { arcs: 'an/arcs', ways: 'an/ways' } as const;
/** Panels that want every click for themselves. */
const BUSY = new Set(['route', 'measure', 'command']);

/** Counts and flows on the map, whatever panel is open. */
export default function AnalyticsOnMap() {
  const map = useMap();
  const lang = useLang();
  const theme = useTheme();
  const { casing } = useMapColors();
  // The Command Center shows its events only.
  const command = useNav((n) => n.panel === 'command');
  const hexes = useNav((n) => n.hexes);
  useHexLoader(command ? null : hexes);
  const shown = useHexes((s) => s.shown);
  const cell = useHexes((s) => s.cell);
  const scale = useScale(shown);
  const counted = useMemo(() => shown && scale && drawHexes(shown, scale, theme, shown.look === 'columns' ? cell?.id : undefined), [shown, scale, theme, shown?.look === 'columns' && cell?.id]);
  useOverlay(HEXES, counted);
  // Cells and heat are not of one kind, but one of them at a time has the id.
  useOverlay(
    'an/cell',
    useMemo((): Overlay | null => (cell && !command && shown?.look !== 'columns' ? { type: 'hexes', cells: [cell.id], colors: [CHOSEN], color: CHOSEN, opacity: 0.85, order: ORDER + 1 } : null), [cell, command, shown?.look]),
  );

  const { data } = useFlowLayer();
  const { key } = useFlowChoice();
  const flows = useMemo(() => (data && key && !command ? drawFlows(fitting(flowsOf(data, key).flows), theme, casing) : null), [data, key, theme, casing, command]);
  useOverlay(FLOWS.arcs, flows?.arcs ?? null);
  useOverlay(FLOWS.ways, flows?.ways ?? null);

  const under = (p: [number, number], radius: number) => {
    // The topmost only: a mark of a layer over a cell is what is meant.
    const hit = map?.queryOverlays(p, radius).find((h) => h.overlay !== 'an/cell');
    if (!hit || hit.index === null) return null;
    if (hit.overlay === HEXES && shown) {
      const [id, value] = [shown.data.cells[hit.index], shown.data.values[hit.index]];
      if (id === undefined || value === undefined) return null;
      const [w, s, e, n] = hit.bounds;
      return { name: valued(lang, shown.data.unit, value), open: () => (hexStore.set({ cell: { id, resolution: shown.data.resolution, centre: [(w + e) / 2, (s + n) / 2] } }), go({ panel: 'analytics' })) };
    }
    const f = hit.overlay === FLOWS.arcs ? flows?.of.arcs[hit.index] : hit.overlay === FLOWS.ways ? flows?.of.ways[hit.index] : undefined;
    return f ? { name: `${f.name || analyticsDict[lang].nameless(f.index + 1)}: ${num(lang, f.value, 3)}`, open: () => go({ panel: 'analytics' }) } : null;
  };
  const panel = useNav((n) => n.panel);
  const some = !!counted || !!flows;
  useMapClick(
    some && !(panel && BUSY.has(panel))
      ? (e) => {
          if (e.features.some((f) => f.layer === 'poi' || f.layer === 'place')) return false;
          const touch = e.originalEvent instanceof PointerEvent && e.originalEvent.pointerType === 'touch';
          const found = under(e.point, touch ? 8 : 3);
          found?.open();
          return !!found;
        }
      : null,
  );
  useHoverName(map, (p) => under(p, 3)?.name ?? null, () => some, counted ?? flows);
  // Nothing on the map to be chosen: the card would tell of a cell nobody sees.
  useEffect(() => {
    if (!hexes || hexes.look === 'heat') hexStore.set({ cell: null });
  }, [hexes]);
  return null;
}

function drawHexes({ data, look, at }: Shown, scale: NonNullable<ReturnType<typeof useScale>>, theme: 'dark' | 'light', chosen?: string): HexOverlay | HeatOverlay | null {
  if (!data.cells.length) return null;
  if (look === 'heat') return { type: 'heat', cells: data.cells, weights: data.values, ramp: RAMPS[theme], opacity: 0.85, order: ORDER };
  const colors = data.values.map((v, i) => (data.cells[i] === chosen ? CHOSEN : scale.colors[classAt(scale.from, v)]!));
  const common = { type: 'hexes', cells: data.cells, colors, color: colors[0]!, order: ORDER } as const;
  if (look === 'cells') return { ...common, opacity: FLAT };
  const lat = mapState.get().map?.camera().center[1] ?? 0;
  return { ...common, heights: heightsOf(data.values, data.max, metresPerPixel(lat, at.zoom)) };
}
