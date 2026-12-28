import { Status, type StatusTone } from '@jafari/maps-ui';
import { useSyncExternalStore } from 'react';
import { useLang, useT } from '../../i18n';
import { date } from '../../i18n/plural';
import { pictureDate } from '../../i18n/satellite';
import { type LayerSource, type LayerTime, nameOf, type Status as Name } from '../../lib/catalog';
import { exact, isDay, relative } from '../../lib/freshness';

const TONES: Record<Name, StatusTone> = { current: 'success', local: 'neutral', stale: 'warning', unavailable: 'danger', empty: 'neutral' };

export function StatusTag({ status }: { status: Name }) {
  const t = useT();
  return <Status tone={TONES[status]}>{t.catalog.status[status]}</Status>;
}

const HALF = 30_000;
/** "5 minutes ago" grows old while it is read. */
export const useNow = () =>
  useSyncExternalStore(
    (f) => {
      const timer = setInterval(f, HALF);
      return () => clearInterval(timer);
    },
    () => Math.floor(Date.now() / HALF) * HALF,
  );

/** When the data was observed or for when it is forecast, and when the server last heard of it. */
export function Fresh({ time }: { time: LayerTime | null }) {
  const t = useT();
  const lang = useLang();
  useNow();
  if (!time) return null;
  const c = t.catalog;
  const word = { observation: c.observed, forecast: c.forecast, reference: c.reference }[time.kind];
  const parts = [
    // The run of a model is neither an observation nor the time it is for.
    time.issued != null && t.forecast.issued(`${date(lang, time.issued, true)} (${relative(time.issued, t, lang)})`),
    time.issued == null && time.observed !== null && word(time.dated && time.dated !== 'day' ? pictureDate(lang, time.observed, time.dated) : time.kind === 'reference' || isDay(time.observed) ? exact(time.observed, lang) : `${exact(time.observed, lang)} (${relative(time.observed, t, lang)})`),
    time.fetched !== null && c.fetched(relative(time.fetched, t, lang)),
  ].filter(Boolean);
  const line = parts.join(', ');
  return <>{line && line[0]!.toLocaleUpperCase(lang) + line.slice(1)}</>;
}

export function SourceLine({ source: s }: { source: LayerSource }) {
  const t = useT();
  const name = nameOf(s.names, useLang(), s.name);
  // Some notices begin with the very words of the attribution.
  const said = s.attribution === name || s.notice?.startsWith(s.attribution);
  return (
    <p className="muted small wrap">
      {t.catalog.source}: {name}
      {!said && `. ${s.attribution}`}
      {s.license && (
        <>
          {'. '}
          {s.url ? (
            <a className="link" href={s.url} target="_blank" rel="noopener noreferrer">
              {s.license.replace(/^LicenseRef-/, '')}
            </a>
          ) : (
            s.license.replace(/^LicenseRef-/, '')
          )}
        </>
      )}
      {s.notice && <span className="cap">{s.notice}</span>}
    </p>
  );
}
