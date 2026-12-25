import { IconButton } from '@jafari/maps-ui';
import { ChevronLeft, ChevronRight, Pause, Play } from 'lucide-react';
import type { CSSProperties } from 'react';
import { useLang, useT } from '../../i18n';
import { date, dayTime } from '../../i18n/plural';
import { weatherDict } from '../../i18n/weather';
import type { CatalogLayer } from '../../lib/catalog';
import { relative } from '../../lib/freshness';
import { useMap } from '../../map/controller';
import { useNow } from '../layers/Fresh';
import { chooseTime, fieldOf, play, stop, useForecastTime, usePlaying } from './store';
import { ageOf, daySpans, placeOf } from './time';
import { when } from './words';
import './weather.css';

/** A narrower day has no room for its name. */
const ROOM = 0.11;

/** For which time the pictures are, and all the times there are: a player with the days for its chapters. */
export function Timeline({ layer: l }: { layer: CatalogLayer }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const map = useMap();
  const now = useNow();
  const time = useForecastTime(l);
  const playing = usePlaying();
  const times = l.raster?.times ?? [];
  if (!time) return null;
  const i = times.indexOf(time);
  const go = (n: number) => times[n] && chooseTime(times[n].at);
  const here = placeOf(times, now);
  const past = time.at < now;
  const days = daySpans(times);
  const today = new Date(now).toDateString();
  const tomorrow = new Date(new Date(now).setDate(new Date(now).getDate() + 1)).toDateString();
  const plain = (ms: number) => date(lang, ms).replace(/[\s.]*\d{4}.*$/, '').replace(/,$/, '');
  const nameOf = (ms: number) => {
    const d = new Date(ms).toDateString();
    return d === today ? c.today : d === tomorrow ? c.tomorrow : `${c.days[new Date(ms).getDay()]}, ${new Date(ms).getDate()}`;
  };
  return (
    <div className="timeline">
      {times.length > 1 && (
        <button type="button" className="timeline__play" aria-label={playing ? c.pause : c.play} data-tip={playing ? c.pause : c.play} onClick={() => (playing || !map ? stop() : void play(map))}>
          {playing ? <Pause size={20} aria-hidden /> : <Play size={20} aria-hidden />}
        </button>
      )}
      <div className="timeline__step">
        <IconButton label={c.earlier} icon={ChevronLeft} disabled={i <= 0} onClick={() => go(i - 1)} />
        <p className="timeline__at" data-past={past || undefined}>
          <b className="jm-num">{new Date(time.at).toTimeString().slice(0, 5)}</b>
          <span>
            {c.days[new Date(time.at).getDay()]}, {plain(time.at)}
          </span>
          {past && <span className="jm-sr">{c.past}</span>}
        </p>
        <IconButton label={c.later} icon={ChevronRight} disabled={i >= times.length - 1} onClick={() => go(i + 1)} />
      </div>
      {times.length > 1 && (
        <div className="timeline__line" style={{ '--at': i / (times.length - 1), '--now': here ?? 0 } as CSSProperties}>
          {/* The slider is as high as the line: a press on a day is a press on its time. */}
          <div className="timeline__days" aria-hidden>
            {days.map((d) => (
              <span key={d.day} data-on={(i >= d.first && i <= d.last) || undefined} data-narrow={d.to - d.from < 0.2 || undefined} style={{ '--from': d.from, '--to': d.to } as CSSProperties}>
                {d.to - d.from >= ROOM && nameOf(d.day)}
              </span>
            ))}
          </div>
          <div className="timeline__rail" aria-hidden>
            {here !== null && <i data-tip={c.now} />}
          </div>
          <input type="range" aria-label={c.for} aria-valuetext={when(lang, time.at)} min={0} max={times.length - 1} step={1} value={i} onChange={(e) => go(+e.target.value)} />
        </div>
      )}
    </div>
  );
}

/** A sum and a maximum are of an interval; the rest is of a moment, and there is nothing to say. */
export function Span({ layer: l }: { layer: CatalogLayer }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const time = useForecastTime(l);
  const words = time?.since != null && { precipitation: c.sum, gusts: c.most }[fieldOf(l)];
  return words ? <p className="muted small">{words(dayTime(lang, time!.since!), dayTime(lang, time!.at))}</p> : null;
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
