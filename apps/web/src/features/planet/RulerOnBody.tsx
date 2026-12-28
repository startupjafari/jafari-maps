import type { Overlay } from '@jafari/maps';
import { useMemo } from 'react';
import { useNav } from '../../lib/nav';
import { useMapColors, useOverlay, usePins } from '../../map/controller';
import { useBody, useWords } from './body';
import { circle, curved, distance } from './geo';
import { crosses, ruler, useRuler } from './ruler';

export function RulerOnBody() {
  const c = useWords();
  const colors = useMapColors();
  const { radius } = useBody();
  const editable = useNav((n) => n.panel === 'measure');
  const { kind, points } = useRuler();
  const ring = useMemo(() => {
    if (kind === 'crater') return points.length === 2 ? circle(points[0]!, distance(points[0]!, points[1]!, radius), radius) : null;
    return kind === 'area' && points.length > 2 ? curved([...points, points[0]!]) : null;
  }, [kind, points, radius]);
  const line = useMemo((): Overlay | null => {
    const coordinates = ring ?? (points.length > 1 ? curved(points) : null);
    return coordinates && { type: 'line', coordinates, color: colors.measure, width: 3, order: 31, outline: { color: colors.casing, width: 1.5 } };
  }, [ring, points, colors]);
  const fill = useMemo((): Overlay | null => (ring && kind === 'area' && !crosses(points) ? { type: 'fill', coordinates: [ring], color: colors.measure, opacity: 0.18, order: 30 } : null), [ring, kind, points, colors]);
  useOverlay('measure-fill', fill);
  useOverlay('measure', line);
  usePins(
    points.map((p, i) => ({
      key: `m${i}`,
      position: p,
      kind: 'vertex',
      label: kind === 'crater' ? (i ? c.measure.edge : c.measure.middle) : c.measure.point(i + 1),
      onDragEnd: editable ? (to) => ruler.set({ points: ruler.get().points.with(i, to) }) : undefined,
    })),
  );
  return null;
}
