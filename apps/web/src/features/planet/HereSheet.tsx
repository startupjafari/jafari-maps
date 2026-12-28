import type { LngLat } from '@jafari/maps';
import { IconButton, Skeleton } from '@jafari/maps-ui';
import { Copy, Share2 } from 'lucide-react';
import { useEffect, useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { usePlace } from '../../lib/place';
import { getElevations } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { go, useNav } from '../../lib/nav';
import { copy, share } from '../../lib/share';
import { cameraStore, type PinSpec, useMap, usePins } from '../../map/controller';
import { SaveButton } from '../object/ObjectSheet';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { getValues, say } from './api';
import { arrive, useBody, useWords } from './body';
import { ReportButton } from './ReportButton';
import { SkyHere } from './SkyHere';
import { StandHere } from './Stand';
import { useAmount, useReading } from './words';

/** What all the layers say about one place, and what stands over it. */
export default function HereSheet({ onClose }: { onClose(): void }) {
  const point = useNav((n) => n.here);
  return point && <Here point={point} onClose={onClose} />;
}

function Here({ point, onClose }: { point: LngLat; onClose(): void }) {
  const t = useT();
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const reading = useReading();
  const { id: body, dataset, layers, radius } = useBody();
  const map = useMap();
  const place = usePlace()(point, 4);
  const plain = `${point[1].toFixed(5)}, ${point[0].toFixed(5)}`;
  const asked = useMemo(() => layers.filter((l) => l.values).slice(0, 16), [layers]);
  const height = useLoad(dataset.terrain ? `${dataset.version} ${point}` : null, (s) => getElevations([point], dataset.id, s));
  const values = useLoad(asked.length ? `${dataset.version} ${point} ${asked.map((l) => l.id)}` : null, (s) => getValues(body, [point], asked.map((l) => l.id), s));
  usePins(useMemo((): PinSpec[] => [{ key: 'here', position: point, label: place, kind: 'pin', onDragEnd: (p) => go({ panel: 'here', here: p }) }], [point, place]));
  useEffect(() => void (map && arrive(point, Math.max(6, cameraStore.get().zoom), radius)), [map, point, radius]);
  return (
    <Sheet
      id={`here-${plain}`}
      title={t.here.title}
      heading={<p className="muted jm-num">{place}</p>}
      onClose={onClose}
      actions={
        <>
          <IconButton label={t.object.copyCoords} icon={Copy} onClick={() => void copy(plain)} />
          <IconButton label={t.object.share} icon={Share2} onClick={() => void share(place)} />
        </>
      }
    >
      <div className="pad actions">
        <SaveButton position={point} name={place} />
        <ReportButton at={point} name={place} />
      </div>
      <StandHere at={point} />
      <dl className="facts">
        <div className="fact">
          <dt>{c.height}</dt>
          <dd>
            {height.loading ? <Skeleton width="50%" /> : height.data?.[0] != null ? amount(height.data[0], 'm', 0) : c.noData}
            <span className="cap muted small">{c.bodies[body]?.heights ?? c.heights}</span>
          </dd>
        </div>
      </dl>
      <SkyHere at={point} />
      {asked.length > 0 && (
        <div className="section">
          <h3>{c.here.layers}</h3>
          {values.error ? (
            <Failure error={values.error} retry={values.reload} waiting={values.waiting} />
          ) : (
            <dl className="kinds">
              {asked.map((l) => {
                const v = values.data?.[l.id]?.[0];
                return (
                  <div key={l.id}>
                    <dt>{say(l.names, lang, l.id)}</dt>
                    <dd className="jm-num">{values.loading ? <Skeleton width={64} /> : v === null || v === undefined ? c.noData : reading(l, v)}</dd>
                  </div>
                );
              })}
            </dl>
          )}
          {asked.some((l) => l.caveat) && <p className="muted small">{c.here.caveat}</p>}
        </div>
      )}
    </Sheet>
  );
}
