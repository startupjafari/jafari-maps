import { IconButton, Range } from '@jafari/maps-ui';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { date, dayTime } from '../../i18n/plural';
import type { CatalogLayer } from '../../lib/catalog';
import { useNow } from '../layers/Fresh';
import { chooseTime, useForecasts, useForecastTime } from './store';

/** For which time the pictures are. A sum has an interval, the rest a moment. */
export function TimeChoice({ layer: l }: { layer: CatalogLayer }) {
  const t = useT();
  const c = t.forecast;
  const lang = useLang();
  const now = useNow();
  const time = useForecastTime(l);
  const times = l.raster?.times ?? [];
  if (!time) return null;
  const i = times.indexOf(time);
  const at = dayTime(lang, time.at);
  const go = (n: number) => times[n] && chooseTime(times[n].at);
  return (
    <>
      <div className="forecast__time">
        <IconButton label={c.earlier} icon={ChevronLeft} disabled={i <= 0} onClick={() => go(i - 1)} />
        <Range label={c.for} value={i} min={0} max={times.length - 1} step={1} text={at} onChange={go} />
        <IconButton label={c.later} icon={ChevronRight} disabled={i >= times.length - 1} onClick={() => go(i + 1)} />
      </div>
      <p className="muted small">
        {time.since !== null && <span className="cap">{c.sum(dayTime(lang, time.since), at)}</span>}
        {l.time?.issued != null && <span className="cap">{c.issued(date(lang, l.time.issued, true))}</span>}
        {time.at < now && <span className="cap forecast__past">{c.past}</span>}
      </p>
    </>
  );
}

/** Over the map while a forecast is on it: nobody should take it for what is outside now. */
export function ForecastBar() {
  const t = useT();
  const on = useForecasts();
  // An interval says more than a moment: the layer with sums speaks for all.
  const l = on.find((x) => x.raster?.times[0]?.since != null) ?? on[0];
  if (!l) return null;
  return (
    <section className="forecast" aria-label={t.forecast.title}>
      <TimeChoice layer={l} />
      {l.status !== 'current' && l.status !== 'local' && <p className="small forecast__past">{t.catalog.statusText[l.status]}</p>}
    </section>
  );
}
