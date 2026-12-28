import type { LngLat } from '@jafari/maps';
import { Button, Note, Skeleton, Switch } from '@jafari/maps-ui';
import { LocateFixed } from 'lucide-react';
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
import { skyAt } from './geo';
import { useSky } from './moment';
import { SkyHere } from './SkyHere';
import { SourceFact } from './Source';
import { MOST_LAYERS, putAway, putOn } from './store';
import { EDGE } from './suntimes';
import { useDay, useReading } from './words';

/** What stands for the weather where there is no air: how hot the ground gets, the Sun over it, and when it rises and sets. */
export default function WeatherSheet({ onClose }: { onClose(): void }) {
  const lang = useLang();
  const c = useWords();
  const place = usePlace();
  const { id: body } = useBody();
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
      <div className="section">
        {c.bodies[body]?.air && <Note>{c.bodies[body].air}</Note>}
        <p className="muted small">{c.weather.press}</p>
        <Button icon={LocateFixed} disabled={!chosen} onClick={() => refine({ here: null })}>
          {c.weather.toCentre}
        </Button>
      </div>
      <Ground at={at} />
      <SkyHere at={at} />
    </Sheet>
  );
}

/** Of every map of temperature its number here, and what that number is: the highest, the lowest, of which dates. */
function Ground({ at }: { at: LngLat }) {
  const lang = useLang();
  const c = useWords();
  const day = useDay();
  const reading = useReading();
  const { id: body, dataset, layers } = useBody();
  const on = useNav((n) => n.bodyLayers);
  const { sun } = useSky();
  const maps = layers.filter((l) => l.group === 'temperature' && l.values);
  const full = layers.filter((l) => !l.base && l.id in on).length >= MOST_LAYERS;
  const { data, error, loading, reload, waiting } = useLoad(maps.length ? `${dataset.version} ${at}` : null, (s) => getValues(body, [at], maps.map((l) => l.id), s), { delay: 300, keep: true });
  if (!maps.length)
    return (
      <div className="section">
        <h3>{c.weather.ground}</h3>
        <p className="muted">{c.weather.none}</p>
      </div>
    );
  return (
    <>
      <div className="section">
        <h3>{c.weather.ground}</h3>
        {sun && <p>{skyAt(at, sun).elevation > EDGE ? c.weather.day : c.weather.night}</p>}
        <p className="muted small">{c.weather.maps}</p>
        {error && <Failure error={error} retry={reload} waiting={waiting} />}
      </div>
      {maps.map((l) => {
        const v = data?.[l.id]?.[0];
        const known = v !== null && v !== undefined;
        return (
          <section key={l.id} className="section" aria-label={say(l.names, lang, l.id)}>
            <h3>{say(l.names, lang, l.id)}</h3>
            <div className="figure" aria-live="polite" aria-busy={loading || undefined}>
              {!data && loading ? (
                <Skeleton height={36} />
              ) : (
                <>
                  <strong className="jm-num">{!known ? c.noData : l.values!.unit === 'K' ? `${num(lang, v - 273.15).replace('-', '\u2212')}\u00A0°C` : reading(l, v)}</strong>
                  {known && l.values!.unit === 'K' && <span className="muted jm-num">{reading(l, v)}</span>}
                </>
              )}
            </div>
            <p className="small">{say(l.description, lang)}</p>
            <p className="muted small">
              {l.acquired?.some(Boolean) && `${c.layers.acquired}: ${l.acquired.filter(Boolean).map(day).join(' – ')}. `}
              {say(l.caveat, lang)} <SourceFact source={l.source} />
            </p>
            <Switch label={c.weather.show} checked={l.id in on} disabled={full && !(l.id in on)} onChange={(yes) => (yes ? putOn(l) : putAway(l.id))} />
          </section>
        );
      })}
    </>
  );
}
