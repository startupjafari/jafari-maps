import { IconButton, Range } from '@jafari/maps-ui';
import { ChevronLeft, ChevronRight, Pause, Play } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { date, dayTime } from '../../i18n/plural';
import { weatherDict } from '../../i18n/weather';
import type { CatalogLayer } from '../../lib/catalog';
import { relative } from '../../lib/freshness';
import { useMap } from '../../map/controller';
import { useNow } from '../layers/Fresh';
import { chooseTime, fieldOf, play, stop, useForecastTime, usePlaying } from './store';
import { ageOf, daysOf, placeOf } from './time';
import { when } from './words';
import './weather.css';

/** For which time the pictures are, and all the times there are. A sum has an interval, the rest a moment. */
export function Timeline({ layer: l }: { layer: CatalogLayer }) {
  const t = useT();
  const lang = useLang();
  const c = weatherDict[lang];
  const map = useMap();
  const now = useNow();
  const time = useForecastTime(l);
  const playing = usePlaying();
  const times = l.raster?.times ?? [];
  if (!time) return null;
  const i = times.indexOf(time);
  const at = when(lang, time.at);
  const go = (n: number) => times[n] && chooseTime(times[n].at);
  const here = placeOf(times, now);
  const side = (p: number) => ({ '--at': p }) as React.CSSProperties;
  const since = time.since !== null && { precipitation: c.sum, gusts: c.most }[fieldOf(l)];
  return (
    <div className="timeline">
      {/* The slider has the same words for a name and a value: over it they would have no room. */}
      <p className="timeline__head" aria-hidden>
        <b className="jm-num">{at}</b>
        <span className={time.at < now ? 'timeline__past' : 'muted'}>{time.at < now ? c.past : relative(time.at, t, lang, now)}</span>
      </p>
      <div className="timeline__row">
        {times.length > 1 && <IconButton className="timeline__play" label={playing ? c.pause : c.play} icon={playing ? Pause : Play} onClick={() => (playing || !map ? stop() : void play(map))} />}
        <IconButton label={c.earlier} icon={ChevronLeft} disabled={i <= 0} onClick={() => go(i - 1)} />
        <div className="timeline__line">
          <Range label={c.for} value={i} min={0} max={times.length - 1} step={1} text={at} onChange={go} />
          <div className="timeline__days" aria-hidden>
            {daysOf(times).map((d) => (
              <span key={d.at} style={side(d.place)}>
                {date(lang, d.at).replace(/[\s.]*\d{4}.*$/, '').replace(/,$/, '')}
              </span>
            ))}
            {here !== null && <i style={side(here)} title={c.now} />}
          </div>
        </div>
        <IconButton label={c.later} icon={ChevronRight} disabled={i >= times.length - 1} onClick={() => go(i + 1)} />
      </div>
      {time.at < now && <p className="jm-sr">{c.past}</p>}
      {since && <p className="timeline__since muted">{since(dayTime(lang, time.since!), dayTime(lang, time.at))}</p>}
    </div>
  );
}

/** When the model was run, and plainly when it is too long ago. `late`: only then. */
export function Issue({ layer: l, late }: { layer: CatalogLayer; late?: boolean }) {
  const t = useT();
  const lang = useLang();
  const c = weatherDict[lang];
  const now = useNow();
  const issued = l.time?.issued ?? null;
  const { old, over } = ageOf({ ...l.time, status: l.status }, l.raster?.times.at(-1)?.at ?? null, now);
  if (issued === null && !old) return null;
  if (!old && late) return null;
  if (!old) return <p className="muted small">{c.issued(date(lang, issued!, true), relative(issued!, t, lang, now))}</p>;
  return (
    <p className="small timeline__past">
      {issued !== null && c.old(`${date(lang, issued, true)} (${relative(issued, t, lang, now)})`)} {over ? c.over : l.status === 'unavailable' && t.catalog.statusText.unavailable}
    </p>
  );
}
