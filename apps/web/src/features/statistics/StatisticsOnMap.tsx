import type { FillOverlay, LineOverlay, LngLat, MapPointerEvent } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { useDataset, useLoad } from '../../lib/data';
import { go, useNav } from '../../lib/nav';
import { getBorders, getStatistics, landOf, valueOf } from '../../lib/statistics';
import { useMap, useMapClick, useMapColors, useOverlay } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { useCatalog } from '../layers/store';
import { statLayers, useScope } from './scope';
import { forget, setRetry, statsStore, useStats, useValue, useView } from './store';
import { Legend } from './Legend';

/** Under the marks of other layers (10), which must stay readable. */
const ORDER = 5;
const FILL = 'stat/areas';

/** The map coloured by an indicator. Loads the values once for a version of the source, the borders once for a dataset. */
export function StatisticsOnMap({ layer, opacity }: { layer: CatalogLayer; opacity: number }) {
  const map = useMap();
  const t = useT();
  const lang = useLang();
  const v = useValue();
  const dataset = useDataset();
  const source = layer.source?.id ?? layer.id;
  const choice = useNav((n) => n.layers[layer.id]);
  const land = layer.regions ? landOf(choice) : null;
  // Of the regions of the world nothing is asked for before there is a country.
  const at = dataset && (!layer.regions || land) ? `${source} ${dataset.id} ${dataset.version} ${land ?? ''}` : null;
  const values = useLoad(at && `${at} ${layer.version}`, (s) => getStatistics(source, dataset!.id, s, land), { keep: true });
  const shapes = useLoad(at && `${at} ${layer.regions ? layer.version : ''}`, (s) => getBorders(source, dataset!.id, s, land), { keep: true });
  const parts = useCatalog((s) => statLayers(s.catalog?.layers ?? []).find((l) => l.regions));
  const list = useLoad(dataset && parts ? `${parts.id} ${parts.version}` : null, (s) => getStatistics(parts!.source?.id ?? parts!.id, dataset!.id, s), { keep: true });
  useEffect(() => {
    if (list.data) statsStore.set({ lands: list.data.units.filter((u) => u.level === 'country') });
  }, [list.data]);
  useEffect(() => {
    statsStore.set({ layer: layer.id, data: values.data ?? null, borders: shapes.data ?? null, error: values.error, bordersError: shapes.error, waiting: values.waiting, bordersWaiting: shapes.waiting });
  }, [layer.id, values.data, shapes.data, values.error, shapes.error, values.waiting, shapes.waiting]);
  useEffect(() => forget, []);
  // `useLoad` itself comes again while the server prepares the borders.
  const failed = [values.error, shapes.error].find((e) => e && e.code !== 'preparing');
  useEffect(() => {
    setRetry(() => {
      if (values.error) values.reload();
      if (shapes.error) shapes.reload();
    });
    if (!failed) return;
    const again = () => {
      if (values.error && !values.waiting) values.reload();
      if (shapes.error && !shapes.waiting) shapes.reload();
    };
    const timer = setTimeout(again, Math.max(30, failed.retryAfter ?? 0) * 1000);
    return () => clearTimeout(timer);
  }, [failed, values.error, shapes.error, values.waiting, shapes.waiting]);

  useScope(layer);
  const { borders } = useStats();
  const view = useView(layer);
  const { casing } = useMapColors();
  const drawn = useMemo(() => {
    if (!view || !borders) return null;
    const areas: LngLat[][][] = [];
    const colors: string[] = [];
    const codes: string[] = [];
    for (const r of view.ranked)
      for (const polygon of borders[r.unit.code] ?? []) {
        areas.push(polygon);
        colors.push(view.colors[r.class]!);
        codes.push(r.unit.code);
      }
    // Without a value there is only the border: a colour would look like one more class.
    const empty = view.missing.flatMap((u) => (borders[u.code] ?? []).flat());
    const fill: FillOverlay | null = areas.length ? { type: 'fill', coordinates: areas, colors, color: colors[0]!, outline: { color: casing, width: 1 }, order: ORDER } : null;
    const lines: LineOverlay | null = empty.length ? { type: 'line', coordinates: empty, color: '#7f8b9f', width: 1.5, order: ORDER + 1 } : null;
    return { fill, lines, codes };
  }, [view, borders, casing]);
  useOverlay(FILL, drawn?.fill ?? null);
  useOverlay('stat/empty', drawn?.lines ?? null);
  useEffect(() => {
    if (drawn?.fill) map?.setOverlayOpacity(FILL, opacity);
  }, [map, drawn, opacity]);

  const area = useNav((n) => (n.panel === 'stats' ? n.area : null));
  const chosen = useMemo((): LineOverlay | null => {
    const rings = area && borders?.[area]?.flat();
    return rings ? { type: 'line', coordinates: rings, color: '#f2b84b', width: 3, outline: { color: '#080b12', width: 1.5 }, order: ORDER + 2 } : null;
  }, [area, borders]);
  useOverlay('stat/chosen', chosen);

  const under = (p: [number, number]) => {
    const hit = map?.queryOverlays(p, 0).find((h) => h.overlay === FILL && h.index !== null);
    return hit ? view?.data.units.find((u) => u.code === drawn?.codes[hit.index!]) : undefined;
  };
  const nameAt = (p: [number, number]) => {
    const u = under(p);
    const value = u && view && valueOf(u, view.indicator, view.year);
    return u && view && value != null ? `${nameOf(u.names, lang, u.code)}: ${v.full(view.indicator, value)}` : null;
  };
  useMapClick((e: MapPointerEvent) => {
    if (e.features.some((f) => f.layer === 'poi' || f.layer === 'place')) return false;
    const u = under(e.point);
    if (!u) return false;
    go({ panel: 'stats', area: u.code });
    return true;
  });
  useHoverName(map, nameAt, () => !!drawn?.fill, drawn, 0);

  const panel = useNav((n) => n.panel);
  if (panel === 'stats' || !view) return null;
  const { indicator, year } = view;
  return (
    <button type="button" className="stat-key" data-sheet={panel ? true : undefined} onClick={() => go({ panel: 'stats', area: null })}>
      <span className="stat-key__title">{nameOf(indicator.names, lang, indicator.id)}</span>
      <span className="muted small">
        {v.unit(indicator)}, {v.period(indicator, year)}
      </span>
      <Legend view={view} missing={view.missing.length} />
      {indicator.derived && <span className="muted small">{t.stats.derived}</span>}
    </button>
  );
}
