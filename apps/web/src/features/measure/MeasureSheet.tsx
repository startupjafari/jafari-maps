import { Button, Note, Segmented, toast } from '@jafari/maps-ui';
import { Crosshair, Layers, Pentagon, Ruler, Trash2, Undo2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useT } from '../../i18n';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { distance, lineLength, ringArea, selfIntersects } from '../../lib/geo';
import { go } from '../../lib/nav';
import { canEditLayers, useSession } from '../../lib/session';
import { freeCentre, useMapClick } from '../../map/controller';
import { addLayer } from '../places/layers';
import { Sheet } from '../Sheet';
import { LineProfile } from './LineProfile';
import { measure, useMeasure } from './store';

export default function MeasureSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const f = useFormat();
  const { kind, points } = useMeasure((s) => s);
  const editor = useSession((s) => !s.user || canEditLayers(s.user));
  const [busy, setBusy] = useState(false);
  const crossing = useMemo(() => kind === 'area' && points.length > 3 && selfIntersects(points), [kind, points]);
  const add = (p: [number, number]) => measure.set({ points: [...measure.get().points, p] });
  useMapClick((e) => {
    add(e.lngLat);
    return true;
  });
  const closed = kind === 'area' && points.length > 2;
  const length = lineLength(closed ? [...points, points[0]!] : points);

  const save = async () => {
    setBusy(true);
    try {
      const geometry = closed
        ? { type: 'Polygon' as const, coordinates: [[...points, points[0]!]] }
        : { type: 'LineString' as const, coordinates: points };
      await addLayer(t.measure.layerName(f.date(Date.now())), { type: 'FeatureCollection', features: [{ type: 'Feature', properties: {}, geometry }] });
      measure.set({ points: [] });
      go({ panel: 'places' });
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    } finally {
      setBusy(false);
    }
  };

  // Two points of an area are not a shape yet.
  const ready = points.length > (kind === 'area' ? 2 : 1) && !crossing;
  return (
    <Sheet id="measure" title={t.measure.title} onClose={onClose} snap="half">
      <div className="section">
        <h3>{t.measure.kind}</h3>
        <Segmented
          label={t.measure.kind}
          value={kind}
          onChange={(k) => measure.set({ kind: k })}
          options={[
            { value: 'distance', label: t.measure.distance, icon: Ruler },
            { value: 'area', label: t.measure.area, icon: Pentagon },
          ]}
        />
      </div>
      <div className="section">
        <h3>{kind === 'area' ? t.measure.area : t.measure.distance}</h3>
        <div className="figure" aria-live="polite">
          {kind === 'area' ? (
            <>
              <strong className="jm-num">{crossing ? '—' : f.area(closed ? ringArea(points) : 0)}</strong>
              <span className="muted jm-num">{closed ? `${t.measure.perimeter} ${f.length(length)}` : points.length ? t.measure.needMore : t.measure.startText}</span>
            </>
          ) : (
            <>
              <strong className="jm-num">{f.length(length)}</strong>
              {points.length < 2 && <span className="muted">{t.measure.startText}</span>}
            </>
          )}
        </div>
        {crossing && <Note tone="warning">{t.measure.crossing}</Note>}
        <div className="tiles">
          <Button icon={Crosshair} onClick={() => add(freeCentre())}>
            {t.measure.atCenter}
          </Button>
          <Button icon={Layers} loading={busy} disabled={!ready || !editor} onClick={save}>
            {t.measure.saveLayer}
          </Button>
          <Button icon={Undo2} disabled={!points.length} onClick={() => measure.set({ points: points.slice(0, -1) })}>
            {t.measure.undo}
          </Button>
          <Button icon={Trash2} disabled={!points.length} onClick={() => measure.set({ points: [] })}>
            {t.measure.clear}
          </Button>
        </div>
      </div>
      {kind === 'distance' && length > 0 && <LineProfile points={points} length={length} />}
      {points.length > 2 && (
        <div className="section">
          <h3>{t.measure.segments}</h3>
          <ol className="segments jm-num">
            {points.slice(1).map((p, i) => (
              <li key={i}>
                <span className="muted">{t.measure.segment(i + 1, i + 2)}</span>
                <span>{f.length(distance(points[i]!, p))}</span>
              </li>
            ))}
            {closed && (
              <li>
                <span className="muted">{t.measure.segment(points.length, 1)}</span>
                <span>{f.length(distance(points.at(-1)!, points[0]!))}</span>
              </li>
            )}
          </ol>
        </div>
      )}
      <div className="section">
        <Note>{t.measure.geodesic}</Note>
      </div>
    </Sheet>
  );
}
