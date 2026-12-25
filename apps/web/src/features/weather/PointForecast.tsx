import type { LngLat } from '@jafari/maps';
import { IconButton } from '@jafari/maps-ui';
import { ChevronLeft, ChevronRight, MoveUp } from 'lucide-react';
import { useEffect, useId, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { date } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { weatherDict } from '../../i18n/weather';
import { type CatalogLayer, getForecast, nameOf, type PointForecast as Data, type PointValue, timeFor } from '../../lib/catalog';
import { useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { relative } from '../../lib/freshness';
import { SourceLine, useNow } from '../layers/Fresh';
import { followCatalog, useCatalog } from '../layers/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { modelsOf, useForecasts, useForecastTime } from './store';
import { ageOf, pagesOf } from './time';
import { dayOf } from './words';
import './weather.css';

/** What the model says of a place. Every source of forecasts once, whether its layers are on or not. */
export function PointForecasts({ point }: { point: LngLat }) {
  useEffect(followCatalog, []);
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  return [...modelsOf(layers)].map(([id, [l]]) => l?.source && <PointForecast key={id} layer={l} point={point} />);
}

function PointForecast({ layer: l, point }: { layer: CatalogLayer; point: LngLat }) {
  const t = useT();
  const lang = useLang();
  const c = weatherDict[lang];
  const id = useId();
  const now = useNow();
  const { data, error, loading, reload } = useLoad(`${l.source!.id} ${l.version} ${point}`, (s) => getForecast(l.source!.id, point, s));
  // Outside the area of the source there is nothing to say.
  if (!loading && !error && !data?.times.length) return null;
  const age = data && ageOf(data, data.times.at(-1)?.at ?? null, now);
  const run = data?.issued != null && `${date(lang, data.issued, true)}`;
  return (
    <section className="section" aria-labelledby={id}>
      <h3 id={id}>{c.here}</h3>
      {age?.old && (
        <p className="small timeline__past">
          {run && c.old(run)} {age.over && c.over}
        </p>
      )}
      {error ? <Failure error={error} retry={reload} /> : !data ? <ListSkeleton rows={6} /> : <Times data={data} layer={l} />}
      {data?.source && (
        <>
          <p className="muted small">
            {nameOf(data.names, lang, '')}. {run && !age?.old && `${c.issued(run, relative(data.issued!, t, lang, now))}. `}
            {c.calculation}
          </p>
          <SourceLine source={data.source} />
        </>
      )}
    </section>
  );
}

/** As a person looks at them; a quantity we do not know comes after these. */
const ORDER = ['temperature', 'dew-point', 'humidity', 'precipitation', 'wind', 'gusts', 'pressure', 'clouds', 'clouds-low', 'clouds-mid', 'clouds-high', 'snow'];
const place = (id: string) => (ORDER.indexOf(id) + ORDER.length + 1) % (ORDER.length + 1);
/** A tenth of these says nothing. */
const WHOLE = new Set(['%', 'hPa']);

/** Quantities down, hours of one day across: four columns fit on a phone without scrolling sideways. */
function Times({ data, layer }: { data: Data; layer: CatalogLayer }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const now = useNow();
  const shown = useForecastTime(layer);
  const onMap = useForecasts().some((l) => l.source?.id === layer.source?.id);
  const pages = pagesOf(data.times);
  const first = (onMap && shown) || timeFor(data.times.map((x) => ({ at: x.at, since: null })), null, now);
  const [turned, setTurned] = useState<number | null>(null);
  const start = Math.max(0, pages.findIndex((p) => p.some((x) => x.at === first?.at)));
  const n = Math.min(pages.length - 1, turned ?? start);
  const page = pages[n];
  if (!page) return null;
  // What no time has a number for is not a row.
  const fields = data.fields.filter((f) => data.times.some((x) => x.values[f.id])).sort((a, b) => place(a.id) - place(b.id));
  const sums = (id: string) => data.times.some((x) => x.values[id]?.since != null);
  return (
    <>
      <div className="hours__head">
        <IconButton label={c.prevPage} icon={ChevronLeft} disabled={n === 0} onClick={() => setTurned(n - 1)} />
        <p role="status">{dayOf(lang, page[0]!.at)}</p>
        <IconButton label={c.nextPage} icon={ChevronRight} disabled={n === pages.length - 1} onClick={() => setTurned(n + 1)} />
      </div>
      <table className="hours jm-num" aria-label={c.here}>
        <thead>
          <tr>
            <th scope="col">
              <span className="jm-sr">{c.quantity}</span>
            </th>
            {page.map((x) => (
              <th key={x.at} scope="col" data-now={(onMap && x.at === shown?.at) || undefined} data-past={x.at < now || undefined}>
                {new Date(x.at).toTimeString().slice(0, 5)}
                {x.at < now && <span className="jm-sr">, {c.past}</span>}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {fields.map((f) => (
            <tr key={f.id}>
              <th scope="row">
                {(Object.hasOwn(c.fields, f.id) && c.fields[f.id]) || nameOf(f.names, lang, f.id)}, {unitName(f.unit, lang)}
                {f.calculated && <span className="muted"> ({c.calculated})</span>}
              </th>
              {page.map((x) => (
                <td key={x.at} data-now={(onMap && x.at === shown?.at) || undefined}>
                  <Cell value={x.values[f.id]} digits={WHOLE.has(f.unit) || f.id === 'snow' ? 0 : 1} />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      <p className="muted small">
        {[sums('precipitation') && c.sums, sums('gusts') && c.gusts, fields.some((f) => f.id === 'wind') && c.arrow, fields.some((f) => f.id === 'humidity' && f.calculated) && c.calculatedText].filter(Boolean).join(' ')}
      </p>
    </>
  );
}

function Cell({ value: v, digits }: { value: PointValue | undefined; digits: number }) {
  const c = weatherDict[useLang()];
  const f = useFormat();
  if (!v) return '—';
  return (
    <>
      {f.number(v.value, digits).replace(/^-(?=.*[1-9])/, '\u2212').replace(/^-/, '')}
      {v.from !== null && v.value > 0 && (
        <>
          <MoveUp size={14} aria-hidden style={{ rotate: `${v.from + 180}deg` }} />
          <span className="jm-sr">, {c.sides[Math.round(v.from / 45) % 8]}</span>
        </>
      )}
    </>
  );
}
