import type { LngLat } from '@jafari/maps';
import { useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { unitName } from '../../i18n/units';
import { weatherDict } from '../../i18n/weather';
import { getForecast, type PointForecast } from '../../lib/catalog';
import { useFormat } from '../../lib/format';
import { useMap } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { fieldOf, useForecasts, useForecastTime, useNearFuture } from './store';
import { quantity } from './words';

/** The grid of a model is coarser than this: places nearer to each other have one answer, of all its times. */
const cell = ([lon, lat]: LngLat): LngLat => [+lon.toFixed(1), +lat.toFixed(1)];
const KEEP = 200;
/** After a failure the server is left alone for a while. */
const PAUSE = 10_000;

/** The number of the colour under a resting mouse. A finger presses the map and reads the whole forecast. */
export function ValueUnderMouse() {
  const map = useMap();
  const lang = useLang();
  const c = weatherDict[lang];
  const f = useFormat();
  const weather = useForecasts();
  const near = useNearFuture();
  const on = weather.length ? weather : near;
  const chosen = useForecastTime(weather[0]);
  const time = weather.length ? chosen : (near[0]?.raster?.times[0] ?? null);
  const known = useRef(new Map<string, PointForecast>());
  const asked = useRef<{ key: string; ctl: AbortController } | null>(null);
  const quiet = useRef(0);
  const [came, tell] = useState(0);
  const source = on[0]?.source?.id;
  const version = on[0]?.version;
  useEffect(() => () => asked.current?.ctl.abort(), []);

  const ask = (at: LngLat, key: string) => {
    if (asked.current?.key === key || Date.now() < quiet.current) return;
    asked.current?.ctl.abort();
    const mine = (asked.current = { key, ctl: new AbortController() });
    getForecast(source!, at, mine.ctl.signal)
      .then((data) => {
        if (known.current.size >= KEEP) known.current.delete(known.current.keys().next().value!);
        known.current.set(key, data);
        tell((n) => n + 1);
      })
      .catch(() => {
        if (!mine.ctl.signal.aborted) quiet.current = Date.now() + PAUSE;
      })
      .finally(() => {
        if (asked.current === mine) asked.current = null;
      });
  };
  useHoverName(
    map,
    (p) => {
      if (!map || !source || !time) return null;
      const lngLat = map.unproject(p);
      // Beside the globe there is no place.
      const back = map.project(lngLat);
      if (!back || Math.hypot(back[0] - p[0], back[1] - p[1]) > 4) return null;
      const at = cell(lngLat);
      const key = `${source} ${version} ${at}`;
      const data = known.current.get(key);
      if (!data) {
        ask(at, key);
        return null;
      }
      const values = data.times.find((x) => x.at === time.at)?.values;
      const said = on.flatMap((l) => {
        const v = values?.[fieldOf(l)];
        const unit = data.fields.find((x) => x.id === fieldOf(l))?.unit;
        if (!v || unit === undefined) return [];
        const amount = `${f.number(v.value, unit === 'mm' || unit === 'm/s' ? 1 : 0).replace(/^-(?=.*[1-9])/, '\u2212').replace(/^-/, '')}\u00A0${unitName(unit, lang)}`;
        return [on.length > 1 ? `${quantity(l, c, lang)}: ${amount}` : amount];
      });
      return said.join(', ') || null;
    },
    () => on.length > 0,
    `${came} ${time?.at} ${on.map((l) => l.id)}`,
    UNDER,
  );
  return null;
}
/** Everything else that has a name lies over the weather. */
const UNDER = -1;
