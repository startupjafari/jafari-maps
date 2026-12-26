import type { LngLat } from '@jafari/maps';
import { Button, IconButton } from '@jafari/maps-ui';
import { Copy, FileText, Share2 } from 'lucide-react';
import { useEffect, useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { nanoDict } from '../../i18n/nano';
import { reverse } from '../../lib/api';
import { can, useDataset, useLoad } from '../../lib/data';
import { formatCoords } from '../../lib/geo';
import { go, useNav } from '../../lib/nav';
import { copy, share } from '../../lib/share';
import { type PinSpec, reveal, useMap, usePins } from '../../map/controller';
import { routeWith } from '../route/store';
import { reportOf } from '../nano/start';
import { Failure, HitBody, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { PassesHere } from '../sky/Passes';
import { PointForecasts } from '../weather/PointForecast';
import { ElevationFact } from './ElevationFact';
import { SaveButton } from './ObjectSheet';
import { sawAt } from './seen';

export function HereSheet({ point, onClose }: { point: LngLat; onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const dataset = useDataset();
  const map = useMap();
  const midway = useNav((n) => n.via.filter(Boolean).length >= 2);
  const searchable = can(dataset, 'search');
  const { data, error, loading, reload } = useLoad(searchable ? `${dataset!.id} ${point} ${lang}` : null, (s) => reverse(point, lang, dataset!.id, 6, s));
  const coords = formatCoords(point);
  const near = data?.[0];
  const name = near && near.distance !== null && near.distance < 40 ? near.name || near.address || coords : coords;

  useEffect(() => {
    if (map) reveal(point);
  }, [map, point]);
  usePins(useMemo((): PinSpec[] => [{ key: 'here', position: point, label: coords, kind: 'pin', onDragEnd: (p) => go({ panel: 'here', here: p }) }], [point, coords]));

  return (
    <Sheet
      id={`here-${coords}`}
      title={name === coords ? t.here.title : name}
      heading={<p className="muted jm-num">{coords}</p>}
      onClose={onClose}
      actions={
        <>
          <IconButton label={t.object.copyCoords} icon={Copy} onClick={() => void copy(coords)} />
          <IconButton label={t.object.share} icon={Share2} onClick={() => void share(name)} />
        </>
      }
    >
      <div className="pad actions">
        <Button onClick={() => routeWith('from', point, name)}>{t.here.from}</Button>
        <Button onClick={() => routeWith('to', point, name)}>{t.here.to}</Button>
        <SaveButton position={point} name={name} />
        <Button icon={FileText} onClick={() => void reportOf({ name: name === coords ? '' : name, at: point, class: 'place', bounds: null, land: null })}>
          {nanoDict[lang].report}
        </Button>
        {midway && <Button onClick={() => routeWith('via', point, name)}>{t.here.via}</Button>}
      </div>
      {dataset?.terrain && (
        <dl className="facts">
          <ElevationFact point={point} />
        </dl>
      )}
      <PointForecasts point={point} />
      {searchable && (
        <div className="section">
          <h3>{t.here.nearby}</h3>
          {error ? (
            <Failure error={error} retry={reload} />
          ) : loading ? (
            <ListSkeleton rows={3} />
          ) : !data?.length ? (
            <p className="muted">{t.here.nothing}</p>
          ) : (
            <ul className="list list--bleed">
              {data.map((h) => (
                <li key={h.id}>
                  <button type="button" className="row" onClick={() => (sawAt(h.id, h.position), go({ panel: 'object', object: h.id, q: '' }))}>
                    <HitBody hit={h} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      <PassesHere point={point} name={name} />
    </Sheet>
  );
}
