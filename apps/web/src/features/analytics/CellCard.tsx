import { IconButton, Skeleton } from '@jafari/maps-ui';
import { X } from 'lucide-react';
import { Fragment } from 'react';
import { useLang, useT } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { ApiError } from '../../lib/api';
import { nameOf } from '../../lib/catalog';
import { useDataset, useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { formatCoords } from '../../lib/geo';
import type { Hexes, Measure } from '../../lib/nav';
import { useCatalog } from '../layers/store';
import { getHexes } from './api';
import { hexStore, type Picked, useWords } from './store';
import { valued } from './words';

/** Closer than any cell is wide: only one of them touches it. */
const EDGE = 1e-6;

/** All that is known of one cell, whatever the map shows. The numbers are the server's own, nothing is computed here. */
export function CellCard({ cell, hexes }: { cell: Picked; hexes: Hexes }) {
  const t = useT();
  const lang = useLang();
  const c = analyticsDict[lang];
  const dataset = useDataset();
  const words = useWords();
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const objects = Object.keys(hexes.layers).length > 0;
  const measures: Measure[] = [...(objects ? (['count', 'density', 'per_thousand'] as const) : []), 'population', 'population_density'];
  const [lon, lat] = cell.centre;
  const { data, error } = useLoad(
    dataset && JSON.stringify([dataset.id, dataset.version, cell.id, hexes.layers, words]),
    async (signal) => {
      const ask = (measure: Measure) =>
        getHexes({ dataset: dataset!.id, bbox: [lon - EDGE, lat - EDGE, lon + EDGE, lat + EDGE], resolution: cell.resolution, measure, layers: hexes.layers, words }, signal).then(
          (a) => ({ measure, answer: a, value: a.values[a.cells.indexOf(cell.id)] ?? null }),
          (e: unknown) => {
            if (e instanceof ApiError && e.code === 'no_population_data') return { measure, answer: null, value: null };
            throw e;
          },
        );
      return Promise.all(measures.map(ask));
    },
    { keep: true },
  );
  const parts = data?.find((x) => x.measure === 'count')?.answer?.layers.filter((l) => l.total > 0) ?? [];
  const guessed = data?.some((x) => x.answer?.estimated);
  return (
    <section className="section" aria-labelledby="hex-cell">
      <div className="section__head">
        <h3 id="hex-cell">{c.cell}</h3>
        <IconButton label={c.closeCell} icon={X} size={18} onClick={() => hexStore.set({ cell: null })} />
      </div>
      {error ? (
        <p className="small">{explain(error).title}</p>
      ) : !data ? (
        <div className="stack" role="status" aria-label={t.app.loading}>
          <Skeleton />
          <Skeleton width="70%" />
        </div>
      ) : (
        <dl className="kinds" aria-live="polite">
          {data.map(({ measure, answer, value }) => (
            <Fragment key={measure}>
              <div>
                <dt>{c.cellMeasures[measure]}</dt>
                <dd className="jm-num">
                  {value !== null && answer ? valued(lang, answer.unit, value) : !answer ? c.noSource : measure === 'count' || measure === 'density' ? c.objects(0) : c.noPeopleHere}
                </dd>
              </div>
              {measure === 'count' &&
                parts.length > 1 &&
                parts.map((p) => (
                  <div key={p.id} className="hex-part">
                    <dt>{nameOf(layers.find((l) => l.id === p.id)?.names ?? {}, lang, p.id)}</dt>
                    <dd className="jm-num">{c.objects(p.total)}</dd>
                  </div>
                ))}
            </Fragment>
          ))}
        </dl>
      )}
      {guessed && <p className="muted small">{c.estimated}</p>}
      <details className="small-print">
        <summary>{c.where}</summary>
        <p className="jm-num wrap">
          {c.centre}: {formatCoords(cell.centre)}. {c.index}: {cell.id}
        </p>
      </details>
    </section>
  );
}
