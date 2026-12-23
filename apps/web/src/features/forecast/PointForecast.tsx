import type { LngLat } from '@jafari/maps';
import { Button, Note } from '@jafari/maps-ui';
import { useEffect, useId, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { date, dayTime } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { type CatalogLayer, getForecast, nameOf, type PointForecast as Data, type PointValue, timeFor } from '../../lib/catalog';
import { useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { SourceLine, useNow } from '../layers/Fresh';
import { followCatalog, useCatalog } from '../layers/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { useForecastTime } from './store';

/** Rows before "Show more": two days. */
const FIRST = 8;

/** What the model says of a place. Every source of forecasts once, whether its layers are on or not. */
export function PointForecasts({ point }: { point: LngLat }) {
  useEffect(followCatalog, []);
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const models = new Map<string, CatalogLayer>();
  for (const l of layers) if (l.raster?.times.length && l.source && !models.has(l.source.id)) models.set(l.source.id, l);
  return [...models].map(([id, l]) => <PointForecast key={id} layer={l} point={point} />);
}

function PointForecast({ layer: l, point }: { layer: CatalogLayer; point: LngLat }) {
  const t = useT();
  const c = t.forecast;
  const lang = useLang();
  const id = useId();
  const { data, error, loading, reload } = useLoad(`${l.source!.id} ${l.version} ${point}`, (s) => getForecast(l.source!.id, point, s));
  // Outside the area of the source there is nothing to say.
  if (!loading && !error && !data?.times.length) return null;
  return (
    <section className="section" aria-labelledby={id}>
      <h3 id={id}>{c.here}</h3>
      {error ? <Failure error={error} retry={reload} /> : !data ? <ListSkeleton rows={3} /> : <Times data={data} layer={l} />}
      {data?.source && (
        <>
          <p className="muted small">
            {nameOf(data.names, lang, '')}
            {data.issued !== null && `. ${c.issued(date(lang, data.issued, true))}`}. {c.model}
          </p>
          {data.status !== 'current' && <Note tone={data.status === 'local' ? 'info' : 'warning'}>{t.catalog.statusText[data.status]}</Note>}
          <SourceLine source={data.source} />
        </>
      )}
    </section>
  );
}

function Times({ data, layer }: { data: Data; layer: CatalogLayer }) {
  const t = useT();
  const c = t.forecast;
  const lang = useLang();
  const now = useNow();
  const onMap = useForecastTime(layer);
  const [all, setAll] = useState(false);
  const next = timeFor(data.times.map((x) => ({ at: x.at, since: null })), null, now);
  const from = all ? 0 : data.times.findIndex((x) => x.at === next?.at);
  const rows = all ? data.times : data.times.slice(from, from + FIRST);
  return (
    <>
      <div className="forecast__scroll" tabIndex={0} role="group" aria-label={c.here}>
        <table className="forecast__table jm-num">
          <thead>
            <tr>
              <th scope="col">{c.time}</th>
              {data.fields.map((f) => (
                <th key={f.id} scope="col">
                  {nameOf(f.names, lang, f.id)}, {unitName(f.unit, lang)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.at} data-now={r.at === onMap?.at || undefined}>
                <th scope="row">
                  {dayTime(lang, r.at)}
                  {r.at < now && <span className="cap forecast__past">{c.past}</span>}
                </th>
                {data.fields.map((f) => (
                  <td key={f.id}>
                    <Cell value={r.values[f.id]} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {data.times.some((x) => Object.values(x.values).some((v) => v.since !== null)) && <p className="muted small">{c.sums}</p>}
      {rows.length < data.times.length && (
        <Button variant="ghost" onClick={() => setAll(true)}>
          {t.app.more}
        </Button>
      )}
    </>
  );
}

function Cell({ value: v }: { value: PointValue | undefined }) {
  const t = useT();
  const f = useFormat();
  if (!v) return '—';
  const side = v.from === null ? null : t.forecast.sides[Math.round(v.from / 45) % 8];
  return (
    <>
      {f.number(v.value, 1).replace(/^-/, '\u2212')}
      {side && v.value > 0 && <span className="cap muted">{side}</span>}
    </>
  );
}
