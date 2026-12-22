import type { Overlay } from '@jafari/maps';
import { useMemo } from 'react';
import { useT } from '../../i18n';
import { densify, selfIntersects } from '../../lib/geo';
import { useMapColors, useOverlay, usePins } from '../../map/controller';
import { measure, useMeasure } from './store';

/** Drawn whenever there is a figure; editable only while the sheet is open. */
export function MeasureOverlay({ editable }: { editable: boolean }) {
  const t = useT();
  const colors = useMapColors();
  const { kind, points } = useMeasure((s) => s);
  const area = kind === 'area' && points.length > 2;
  const line = useMemo(
    (): Overlay | null =>
      points.length > 1
        ? {
            type: 'line',
            coordinates: densify(area ? [...points, points[0]!] : points),
            color: colors.measure,
            width: 3,
            order: 31,
            outline: { color: colors.casing, width: 1.5 },
          }
        : null,
    [points, area, colors],
  );
  const fill = useMemo(
    (): Overlay | null => (area && !selfIntersects(points) ? { type: 'fill', coordinates: [densify([...points, points[0]!])], color: colors.measure, opacity: 0.18, order: 30 } : null),
    [points, area, colors],
  );
  useOverlay('measure-fill', fill);
  useOverlay('measure', line);
  usePins(
    points.map((p, i) => ({
      key: `m${i}`,
      position: p,
      kind: 'vertex',
      label: t.measure.vertex(i + 1),
      onDragEnd: editable ? (to) => measure.set({ points: measure.get().points.with(i, to) }) : undefined,
    })),
  );
  return null;
}
