import { Button, Note, Segmented, Select, Skeleton, State } from '@jafari/maps-ui';
import { ChartColumn, MapPin, SearchX } from 'lucide-react';
import { useDeferredValue, useEffect, useId, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { useFormat } from '../../lib/format';
import { go, nav, useNav } from '../../lib/nav';
import { compared, type Indicator, type Level, newest, onLevel, type Territory, valueOf } from '../../lib/statistics';
import { framing, mapState } from '../../map/controller';
import { SourceLine } from '../layers/Fresh';
import { choose, followCatalog, isOn, useCatalog } from '../layers/store';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { Legend } from './Legend';
import { pick, retryStats, statsStore, useStats, useValue, useView, type View } from './store';

export default function StatisticsSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const lang = useLang();
  useEffect(followCatalog, []);
  const catalog = useCatalog((s) => s.catalog);
  const choices = useNav((n) => n.layers);
  const area = useNav((n) => n.area);
  const all = catalog?.layers.filter((l) => l.statistics && !l.closed && l.status !== 'empty') ?? [];
  const layer = all.find((l) => isOn(l, choices)) ?? all[0];
  // A link to the sheet is a wish to see the map of it.
  useEffect(() => {
    if (layer && !isOn(layer, nav.get().layers)) choose(layer, true);
  }, [layer?.id]);
  const { data, error, waiting } = useStats();
  const view = useView(layer);
  const unit = data?.units.find((u) => u.code === area && u.level !== 'country');

  if (layer && view && unit) return <Card key={unit.code} layer={layer} view={view} unit={unit} onClose={onClose} />;
  return (
    <Sheet id="stats" title={t.stats.title} heading={view && <p className="muted">{nameOf(view.indicator.names, lang, view.indicator.id)}</p>} onClose={onClose} mapFirst={view}>
      {layer && view ? (
        <Overview layer={layer} view={view} />
      ) : catalog && !catalog.preparing && !layer ? (
        <State icon={ChartColumn} title={t.stats.off} text={t.stats.offText} />
      ) : error ? (
        <Failure error={error} retry={retryStats} waiting={waiting} />
      ) : (
        <div className="pad stack" role="status" aria-label={t.app.loading}>
          <Skeleton height={44} />
          <Skeleton height={44} />
          <Skeleton width="60%" />
        </div>
      )}
    </Sheet>
  );
}

function Overview({ layer, view }: { layer: CatalogLayer; view: View }) {
  const t = useT();
  const s = t.stats;
  const lang = useLang();
  const v = useValue();
  const id = useId();
  const { borders, bordersError, bordersWaiting } = useStats();
  const [text, setText] = useState('');
  const q = useDeferredValue(text).trim().toLocaleLowerCase(lang);
  const { indicator, year, level, ranked, missing, data } = view;
  const country = data.units.find((u) => u.level === 'country');
  const whole = country ? valueOf(country, indicator, year) : null;
  const matches = (u: Territory) => !q || Object.values(u.names).some((n) => n.toLocaleLowerCase(lang).includes(q));
  const rows = ranked.filter((r) => matches(r.unit));
  const empty = missing.filter((u) => matches(u));
  const max = Math.max(...ranked.map((r) => Math.abs(r.value)), 0);
  const parent = (u: Territory) => nameOf(data.units.find((p) => p.code === u.parent && p.level === 'region')?.names ?? {}, lang, '');
  return (
    <>
      <div className="pad stack">
        <Select
          label={s.indicator}
          value={indicator.id}
          options={data.indicators.map((i) => ({ value: i.id, label: nameOf(i.names, lang, i.id) }))}
          onChange={(x) => {
            const next = data.indicators.find((i) => i.id === x);
            // The same year, where the other table has it.
            if (next) pick(layer, { indicator: next, year: next.years.includes(year) ? year : next.years.at(-1)!, level: next.levels.includes(level) ? level : 'region' });
          }}
        />
        <Select label={s.year} value={String(year)} options={[...indicator.years].reverse().map((y) => ({ value: String(y), label: v.period(indicator, y) }))} onChange={(y) => pick(layer, { ...view, year: Number(y) })} />
        {indicator.levels.includes('district') && (
          <Segmented<Level>
            label={s.level}
            value={level}
            onChange={(l) => pick(layer, { ...view, level: l })}
            options={[
              { value: 'region', label: s.region },
              { value: 'district', label: s.district },
            ]}
          />
        )}
      </div>
      <section className="section stack stack--tight" aria-labelledby={`${id}-k`}>
        <h3 id={`${id}-k`}>
          {v.unit(indicator)}, {v.period(indicator, year)}
        </h3>
        {ranked.length ? <Legend view={view} missing={missing.length} /> : <p className="muted small">{s.none}</p>}
        <p className="small">
          {s.country}: <span className="jm-num">{whole === null ? s.noData : v.full(indicator, whole)}</span>
        </p>
        <About indicator={indicator} borders={data.borders} />
        {bordersError && !bordersWaiting ? (
          <>
            <Note tone="warning">{s.bordersFailed}</Note>
            <Button onClick={retryStats}>{t.app.retry}</Button>
          </>
        ) : (
          borders && !Object.keys(borders).length && <Note>{s.borders}</Note>
        )}
      </section>
      <section className="section stack stack--tight" aria-labelledby={`${id}-l`}>
        <h3 id={`${id}-l`}>{s.list}</h3>
        <input className="jm-input" type="search" autoComplete="off" aria-label={s.find} placeholder={s.find} value={text} maxLength={60} onChange={(e) => setText(e.target.value)} />
        <ol className="list--bleed">
          {rows.map((r) => (
            <li key={r.unit.code}>
              <button type="button" className="row stat-row" onClick={() => open(r.unit)}>
                <span className="stat-row__place jm-num">{r.place}</span>
                <span className="row__text">
                  <span className="row__title">{nameOf(r.unit.names, lang, r.unit.code)}</span>
                  {level === 'district' && parent(r.unit) && <span className="row__sub">{parent(r.unit)}</span>}
                  <span className="stat-row__bar" aria-hidden>
                    <i style={{ width: `${max ? (Math.abs(r.value) / max) * 100 : 0}%` }} />
                  </span>
                </span>
                <span className="jm-num">{v.number(indicator, r.value)}</span>
              </button>
            </li>
          ))}
          {empty.map((u) => (
            <li key={u.code}>
              <button type="button" className="row stat-row" onClick={() => open(u)}>
                <span className="stat-row__place">—</span>
                <span className="row__text">
                  <span className="row__title">{nameOf(u.names, lang, u.code)}</span>
                  {level === 'district' && parent(u) && <span className="row__sub">{parent(u)}</span>}
                </span>
                <span className="muted small">{s.noData}</span>
              </button>
            </li>
          ))}
        </ol>
        {!rows.length && !empty.length && <State icon={SearchX} title={t.search.none} />}
      </section>
      <Source layer={layer} view={view} />
    </>
  );
}

function open(u: Territory) {
  go({ area: u.code });
  show(u);
}

/** The whole territory in the free part of the map. */
function show(u: Territory) {
  const { map } = mapState.get();
  const shape = borderOf(u);
  if (!map || !shape) return;
  map.fitBounds(shape, { padding: framing(32), maxZoom: 11 });
}
function borderOf(u: Territory): [number, number, number, number] | null {
  const points = statsStore.get().borders?.[u.code]?.flat(2);
  if (!points?.length) return null;
  const b: [number, number, number, number] = [180, 90, -180, -90];
  for (const [x, y] of points) {
    b[0] = Math.min(b[0], x);
    b[1] = Math.min(b[1], y);
    b[2] = Math.max(b[2], x);
    b[3] = Math.max(b[3], y);
  }
  return b;
}

function About({ indicator: i, borders }: { indicator: Indicator; borders: string }) {
  const t = useT();
  const s = t.stats;
  const lang = useLang();
  const about = nameOf(i.about, lang, '');
  return (
    <>
      {i.derived && (
        <p className="small">
          <strong>{s.derived}.</strong> {s.derivedText}
        </p>
      )}
      {about && <p className="muted small">{about}</p>}
      {i.total && <p className="muted small">{s.total}</p>}
      {i.unit === 'per_km2' && borders && (
        <p className="muted small">
          {s.areaSource(borders)}. {s.coast}
        </p>
      )}
    </>
  );
}

function Source({ layer, view }: { layer: CatalogLayer; view: View }) {
  const t = useT();
  const lang = useLang();
  const f = useFormat();
  const { page } = view.indicator;
  return (
    <div className="section stack stack--tight">
      {page && (
        <p className="small">
          <a className="link" href={page} target="_blank" rel="noopener noreferrer">
            {t.stats.table}: {nameOf(view.indicator.names, lang, view.indicator.id)}
          </a>
        </p>
      )}
      {view.data.fetched !== null && (
        <p className="muted small">
          {t.stats.version}: {f.date(view.data.fetched)}
        </p>
      )}
      {layer.source && <SourceLine source={layer.source} />}
    </div>
  );
}

function Card({ layer, view, unit, onClose }: { layer: CatalogLayer; view: View; unit: Territory; onClose(): void }) {
  const t = useT();
  const s = t.stats;
  const lang = useLang();
  const f = useFormat();
  const v = useValue();
  const id = useId();
  const { data, indicator } = view;
  const country = data.units.find((u) => u.level === 'country');
  const name = nameOf(unit.names, lang, unit.code);
  const region = nameOf(data.units.find((u) => u.code === unit.parent && u.level === 'region')?.names ?? {}, lang, '');
  const years = indicator.years.flatMap((y) => {
    const value = valueOf(unit, indicator, y);
    return value === null ? [] : [{ y, value }];
  });
  const place = view.ranked.find((r) => r.unit.code === unit.code);
  return (
    <Sheet id={`stats/${unit.code}`} title={name} heading={region && <p className="muted">{region}</p>} onBack={() => go({ area: null })} onClose={onClose}>
      <div className="pad actions">
        <Button icon={MapPin} onClick={() => show(unit)}>
          {s.show}
        </Button>
      </div>
      <dl className="facts">
        {data.indicators.map((i) => {
          const now = i.id === indicator.id ? { year: view.year, value: valueOf(unit, i, view.year) } : newest(unit, i);
          const value = now?.value ?? null;
          // A table of regions says nothing of districts: that is not a gap in the data.
          if (value === null && unit.level === 'district' && !i.levels.includes('district')) return null;
          return (
            <div key={i.id} className="fact" data-chosen={i.id === indicator.id || undefined}>
              <dt>{nameOf(i.names, lang, i.id)}</dt>
              <dd>
                {now === null || value === null ? (
                  <span className="muted">{s.noData}</span>
                ) : (
                  <>
                    <span className="jm-num">{v.full(i, value)}</span>
                    <span className="cap muted small">
                      {v.period(i, now.year)}
                      {i.derived && `. ${s.derived}`}
                    </span>
                    <span className="cap small">
                      <Beside indicator={i} value={value} country={country ? valueOf(country, i, now.year) : null} />
                    </span>
                  </>
                )}
              </dd>
            </div>
          );
        })}
        {unit.area !== null && (
          <div className="fact">
            <dt>{s.area}</dt>
            <dd>
              <span className="jm-num">{f.area(unit.area * 1e6)}</span>
              <span className="cap muted small">{s.areaSource(data.borders)}</span>
            </dd>
          </div>
        )}
        <div className="fact">
          <dt>{s.code}</dt>
          <dd className="jm-num">{unit.code}</dd>
        </div>
      </dl>
      <section className="section stack stack--tight" aria-labelledby={id}>
        <h3 id={id}>
          {nameOf(indicator.names, lang, indicator.id)}. {s.byYear}
        </h3>
        {place && onLevel(unit, view.level) && <p className="small">{s.rank(place.place, view.ranked.length)}, {v.period(indicator, view.year)}</p>}
        {years.length ? (
          <table className="stat-years">
            <thead>
              <tr>
                <th scope="col">{s.year}</th>
                <th scope="col">{v.unit(indicator)}</th>
              </tr>
            </thead>
            <tbody>
              {years.reverse().map(({ y, value }) => (
                <tr key={y} aria-current={y === view.year || undefined}>
                  <th scope="row">
                    <button type="button" className="link" onClick={() => pick(layer, { ...view, year: y })}>
                      {indicator.period === 'school' ? s.period.school(y) : y}
                    </button>
                  </th>
                  <td className="jm-num">{v.number(indicator, value)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          <p className="muted small">{s.noData}</p>
        )}
        <About indicator={indicator} borders={data.borders} />
      </section>
      <Source layer={layer} view={view} />
    </Sheet>
  );
}

function Beside({ indicator: i, value, country }: { indicator: Indicator; value: number; country: number | null }) {
  const t = useT();
  const s = t.stats;
  const f = useFormat();
  const v = useValue();
  const c = compared(i, value, country);
  if (!c || country === null) return <>{s.noCountry}</>;
  const percent = (x: number) => `${f.number(x, x < 1 ? 2 : x < 10 ? 1 : 0)}\u00A0%`;
  const points = c.is === 'points' ? `${f.number(Math.abs(c.points), i.decimals)}\u00A0${s.points}` : '';
  const text = c.is === 'share' ? s.share(percent(c.percent)) : c.is === 'same' ? s.same : c.is === 'points' ? (c.points > 0 ? s.more(points) : s.less(points)) : s[c.is](percent(c.percent));
  return (
    <>
      {text} ({s.countryOf(v.full(i, country))})
    </>
  );
}
