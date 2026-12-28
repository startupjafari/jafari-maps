import type { LngLat } from '@jafari/maps';
import { Skeleton, Switch } from '@jafari/maps-ui';
import { useMemo } from 'react';
import { useLang } from '../../i18n';
import { num } from '../../i18n/plural';
import { weatherDict } from '../../i18n/weather';
import { useLoad } from '../../lib/data';
import { refine, useNav } from '../../lib/nav';
import { usePlace } from '../../lib/place';
import { useStore } from '../../lib/store';
import { cameraStore, freeCentre, type PinSpec, useMapClick, usePins } from '../../map/controller';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { getValues, say } from './api';
import { useBody, useWords } from './body';
import { SkyHere } from './SkyHere';
import { SourceFact } from './Source';
import { MOST_LAYERS, putAway, putOn } from './store';
import { useDay, useReading } from './words';

/** What stands for the weather where there is no air: how hot the ground gets, the Sun over it, and when it rises and sets. */
export default function WeatherSheet({ onClose }: { onClose(): void }) {
  const lang = useLang();
  const c = useWords();
  const place = usePlace();
  const chosen = useNav((n) => n.here);
  // Follows the map until a place is chosen.
  const middle = useStore(cameraStore, () => freeCentre().map((v) => v.toFixed(2)).join(' '));
  const at = useMemo(() => chosen ?? (middle.split(' ').map(Number) as LngLat), [chosen, middle]);
  useMapClick((e) => {
    if (e.lngLat.every(Number.isFinite)) refine({ here: e.lngLat });
    return true;
  });
  usePins(useMemo((): PinSpec[] => (chosen ? [{ key: 'weather', position: chosen, label: place(chosen, 4), kind: 'pin', onDragEnd: (p) => refine({ here: p }) }] : []), [chosen, place]));
  return (
    <Sheet
      id="weather"
      title={weatherDict[lang].title}
      heading={
        <p className="muted jm-num">
          {chosen ? c.weather.chosen : c.weather.centre}: {place(at, chosen ? 4 : 2)}
        </p>
      }
      onClose={onClose}
    >
      <Ground at={at} />
      <SkyHere at={at} />
    </Sheet>
  );
}

/** Of every map of temperature its number here, and when it was so. */
function Ground({ at }: { at: LngLat }) {
  const lang = useLang();
  const c = useWords();
  const day = useDay();
  const reading = useReading();
  const { id: body, dataset, layers } = useBody();
  const on = useNav((n) => n.bodyLayers);
  const maps = layers.filter((l) => l.group === 'temperature' && l.values);
  const full = layers.filter((l) => !l.base && l.id in on).length >= MOST_LAYERS;
  const { data, error, loading, reload, waiting } = useLoad(maps.length ? `${dataset.version} ${at}` : null, (s) => getValues(body, [at], maps.map((l) => l.id), s), { delay: 300, keep: true });
  const dates = maps[0]?.acquired?.filter(Boolean).map(day).join(' – ');
  return (
    <div className="section">
      <h3>{c.weather.ground}</h3>
      {!maps.length ? (
        <p className="muted">{c.weather.none}</p>
      ) : error ? (
        <Failure error={error} retry={reload} waiting={waiting} />
      ) : (
        <dl className="facts facts--flush" aria-live="polite" aria-busy={loading || undefined}>
          {maps.map((l) => {
            const v = data?.[l.id]?.[0];
            return (
              <div key={l.id} className="fact">
                <dt>{say(l.names, lang, l.id)}</dt>
                <dd className="jm-num">
                  {!data ? <Skeleton width="50%" /> : v === null || v === undefined ? c.noData : l.values!.unit === 'K' ? `${num(lang, v - 273.15).replace('-', '\u2212')}\u00A0°C` : reading(l, v)}
                </dd>
              </div>
            );
          })}
        </dl>
      )}
      {maps.map((l) => (
        <Switch key={l.id} label={c.weather.onMap(say(l.names, lang, l.id))} checked={l.id in on} disabled={full && !(l.id in on)} onChange={(yes) => (yes ? putOn(l) : putAway(l.id))} />
      ))}
      {maps[0] && (
        <p className="muted small wrap">
          {dates && c.weather.maps(dates)} {c.bodies[body]?.air} {c.source}: <SourceFact source={maps[0].source} />
        </p>
      )}
    </div>
  );
}
