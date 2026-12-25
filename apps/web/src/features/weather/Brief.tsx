import type { LngLat } from '@jafari/maps';
import { Button, Skeleton } from '@jafari/maps-ui';
import { Clock } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useLang } from '../../i18n';
import { unitName } from '../../i18n/units';
import { weatherDict } from '../../i18n/weather';
import { type CatalogLayer, getForecast, timeFor } from '../../lib/catalog';
import { useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { go } from '../../lib/nav';
import { freeCentre, useMap } from '../../map/controller';
import { useNow } from '../layers/Fresh';
import { useForecasts, useForecastTime } from './store';
import { skyOf } from './time';
import { when } from './words';

const near = (p: LngLat): LngLat => [+p[0].toFixed(2), +p[1].toFixed(2)];
/** The middle of what is seen of the map, once it has stopped. */
function useCentre(): LngLat {
  const map = useMap();
  const [at, setAt] = useState(() => near(freeCentre()));
  useEffect(() => {
    if (!map) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        const p = near(freeCentre());
        setAt((old) => (old[0] === p[0] && old[1] === p[1] ? old : p));
      }, 400);
    };
    look();
    const off = map.on('moveend', look);
    return () => {
      clearTimeout(timer);
      off();
    };
  }, [map]);
  return at;
}

/** The weather as people say it: how warm, what the sky is like, what wind; of the middle of the map and of the time below it. */
export function Brief({ layer: l }: { layer: CatalogLayer }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const f = useFormat();
  const now = useNow();
  const at = useCentre();
  const shown = useForecastTime(useForecasts()[0]);
  const { data, error } = useLoad(`${l.source!.id} ${l.version} ${at}`, (s) => getForecast(l.source!.id, at, s), { keep: true });
  const first = shown ?? timeFor(data?.times.map((x) => ({ at: x.at, since: null })) ?? [], null, now);
  const x = data?.times.find((t) => t.at === first?.at);
  const v = (id: string) => x?.values[id];
  const unit = (id: string) => unitName(data?.fields.find((k) => k.id === id)?.unit ?? '', lang);
  const number = (n: number, digits = 0) => f.number(n, digits).replace(/^-(?=.*[1-9])/, '\u2212').replace(/^-/, '');
  const [warm, wind, wet] = [v('temperature'), v('wind'), v('humidity')];
  const sky = skyOf({ clouds: v('clouds')?.value ?? null, rain: v('precipitation')?.value ?? null, warm: warm?.value ?? null });
  const words = sky.map((s) => c.sky[s]).join(', ');
  return (
    <section className="section brief" aria-labelledby="brief">
      <h3 id="brief">{c.brief}</h3>
      {!data && !error ? (
        <div role="status" aria-label={c.brief} className="stack stack--tight">
          <Skeleton height={32} width="40%" />
          <Skeleton width="70%" />
        </div>
      ) : !x ? (
        <p className="muted small">{error ? c.briefFailed : c.briefNone}</p>
      ) : (
        <div role="status" className="stack stack--tight">
          <p className="brief__main">
            {warm && (
              <strong className="jm-num">
                {number(warm.value)}
                {unit('temperature')}
              </strong>
            )}
            {words && <span>{words[0]!.toLocaleUpperCase(lang) + words.slice(1)}</span>}
          </p>
          <p className="small">
            {[wind && `${c.fields.wind}: ${number(wind.value)}\u00A0${unit('wind')}${wind.from !== null && wind.value > 0 ? `, ${c.sides[Math.round(wind.from / 45) % 8]}` : ''}`, wet && `${c.fields.humidity}: ${number(wet.value)}\u00A0${unit('humidity')}`].filter(Boolean).join('. ')}
          </p>
          <p className="muted small">{when(lang, x.at)}</p>
        </div>
      )}
      <Button block icon={Clock} onClick={() => go({ panel: 'here', here: freeCentre() })}>
        {c.centre}
      </Button>
      <p className="muted small hint">{c.click}</p>
    </section>
  );
}
