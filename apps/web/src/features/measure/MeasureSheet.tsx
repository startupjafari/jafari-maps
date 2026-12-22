import { Button, IconButton, Note, Segmented, State, toast } from '@jafari/maps-ui';
import { Crosshair, Layers, Pentagon, Ruler, Trash2, Undo2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useT } from '../../i18n';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { distance, lineLength, ringArea, selfIntersects } from '../../lib/geo';
import { go } from '../../lib/nav';
import { canEditLayers, useSession } from '../../lib/session';
import { cameraStore, useMapClick } from '../../map/controller';
import { addLayer } from '../places/layers';
import { Sheet } from '../Sheet';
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

  return (
    <Sheet id="measure" title={t.measure.title} onClose={onClose} snap="half" actions={
      points.length > 0 && (
        <>
          <IconButton label={t.measure.undo} icon={Undo2} onClick={() => measure.set({ points: points.slice(0, -1) })} />
          <IconButton label={t.measure.clear} icon={Trash2} onClick={() => measure.set({ points: [] })} />
        </>
      )
    }>
      <div className="pad stack">
        <Segmented
          label={t.measure.kind}
          value={kind}
          onChange={(k) => measure.set({ kind: k })}
          options={[
            { value: 'distance', label: t.measure.distance, icon: Ruler },
            { value: 'area', label: t.measure.area, icon: Pentagon },
          ]}
        />
        {points.length > 1 && (
          <div className="figure" aria-live="polite">
            {kind === 'area' ? (
              <>
                <strong className="jm-num">{closed && !crossing ? f.area(ringArea(points)) : '—'}</strong>
                {closed ? (
                  <span className="muted jm-num">
                    {t.measure.perimeter} {f.length(length)}
                  </span>
                ) : (
                  <span className="muted">{t.measure.needMore}</span>
                )}
              </>
            ) : (
              <strong className="jm-num">{f.length(length)}</strong>
            )}
          </div>
        )}
        {crossing && <Note tone="warning">{t.measure.crossing}</Note>}
      </div>
      {points.length < 2 && <State icon={Crosshair} title={t.measure.start} text={t.measure.startText} />}
      <div className="pad actions">
        <Button icon={Crosshair} onClick={() => add(cameraStore.get().center)}>
          {t.measure.atCenter}
        </Button>
        {points.length > 1 && !crossing && editor && (
          <Button icon={Layers} loading={busy} onClick={save}>
            {t.measure.saveLayer}
          </Button>
        )}
      </div>
      {points.length > 2 && (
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
      )}
      <div className="pad">
        <Note>{t.measure.geodesic}</Note>
      </div>
    </Sheet>
  );
}
