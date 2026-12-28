import type { LngLat } from '@jafari/maps';
import { Note, Skeleton } from '@jafari/maps-ui';
import { useMemo } from 'react';
import { useLang } from '../../i18n';
import { date, num } from '../../i18n/plural';
import { usePlace } from '../../lib/place';
import { useNav } from '../../lib/nav';
import { Failure } from '../search/SearchSheet';
import { useBody, useWords } from './body';
import { phaseName, phaseOf, skyAt, solarTime } from './geo';
import { useSky } from './moment';
import { More } from './More';
import { AHEAD, EDGE, sunTimes } from './suntimes';

export const clock = (hours: number) => {
  const m = Math.floor(hours * 60) % 1440;
  return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
};

/** Beyond the tables there is no answer, and the span of the tables is said instead of it. */
export function NoSky() {
  const c = useWords();
  const lang = useLang();
  const { sky, ephemeris } = useBody();
  if (sky.error) return <Failure error={sky.error} retry={sky.reload} waiting={sky.waiting} />;
  if (sky.loading) return <Skeleton height={64} />;
  return <Note>{ephemeris ? c.sky.beyond(date(lang, ephemeris.from), date(lang, ephemeris.to)) : c.sky.none}</Note>;
}

/** Day or night, when it changes, and the Earth in the sky of a place. */
export function SkyHere({ at }: { at: LngLat }) {
  const c = useWords();
  const lang = useLang();
  const place = usePlace();
  const { radius, sky } = useBody();
  const { at: moment, sun, earth } = useSky();
  const deg = (v: number) => `${num(lang, v, 1).replace('-', '\u2212')}°`;
  const s = sun && skyAt(at, sun);
  const e = earth && skyAt(at, earth.position, earth.km ? (earth.km * 1000) / radius : Infinity);
  const phase = sun && earth && phaseOf(sun, earth.position);
  // Only a link or Jafari Nano takes it away from now.
  const chosen = useNav((n) => n.time !== null);
  const track = sky.data?.sun;
  const [lon, lat] = at;
  const next = useMemo(() => (track ? sunTimes(track, [lon, lat], moment) : null), [track, lon, lat, moment]);
  // To the hour: the relief moves it by more than that.
  const when = (ms: number | null) => (ms !== null ? c.sky.about(date(lang, Math.round(ms / 3_600_000) * 3_600_000, true)) : next?.ended ? c.sky.until(date(lang, next.ended)) : c.sky.neverSo(AHEAD));
  return (
    <div className="section">
      <h3>{c.sky.title}</h3>
      {!sun && !earth ? (
        <NoSky />
      ) : (
        <dl className="facts facts--flush">
          {chosen && (
            <div className="fact">
              <dt>{c.sky.moment}</dt>
              <dd className="jm-num">{date(lang, moment, true)}</dd>
            </div>
          )}
          {s && (
            <div className="fact">
              <dt>{c.sky.sun}</dt>
              <dd>
                {s.elevation > EDGE ? c.sky.day : c.sky.night}
                <span className="cap muted small jm-num">{s.elevation > 0 ? c.sky.above(deg(s.elevation), deg(Math.round(s.azimuth * 10) / 10 % 360)) : c.sky.below(deg(-s.elevation))}</span>
              </dd>
            </div>
          )}
          {next &&
            [{ k: 'rise' as const, ms: next.rise }, { k: 'set' as const, ms: next.set }].sort((a, b) => (a.ms ?? Infinity) - (b.ms ?? Infinity)).map(({ k, ms }) => (
              <div key={k} className="fact">
                <dt>{c.sky[k]}</dt>
                <dd className="jm-num">{when(ms)}</dd>
              </div>
            ))}
          {e && earth && (
            <div className="fact">
              <dt>{c.sky.earth}</dt>
              <dd>
                {e.elevation > 0 ? c.sky.above(deg(e.elevation), deg(Math.round(e.azimuth * 10) / 10 % 360)) : c.sky.hidden}
                {phase && e.elevation > 0 && <span className="cap muted small jm-num">{c.sky.earthLit(num(lang, (1 - phase.lit) * 100))}</span>}
              </dd>
            </div>
          )}
        </dl>
      )}
      {(s || e) && (
        <More>
          <p className="muted small">{c.sky.smooth}</p>
          <dl className="facts facts--flush">
            {sun && (
              <div className="fact">
                <dt>{c.sky.solarTime}</dt>
                <dd>
                  <span className="jm-num">{clock(solarTime(at[0], sun))}</span>
                  <span className="cap muted small">{c.sky.solarTimeHint}</span>
                </dd>
              </div>
            )}
            {phase && (
              <div className="fact">
                <dt>{c.sky.phase}</dt>
                <dd>
                  {c.sky.phases[phaseName(phase)]}
                  <span className="cap muted small jm-num">{c.sky.lit(num(lang, phase.lit * 100))}</span>
                </dd>
              </div>
            )}
            {sun && (
              <div className="fact">
                <dt>{c.sky.overhead}</dt>
                <dd className="jm-num">{place(sun, 1)}</dd>
              </div>
            )}
          </dl>
        </More>
      )}
    </div>
  );
}
