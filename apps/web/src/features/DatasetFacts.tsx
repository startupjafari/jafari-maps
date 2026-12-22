import type { DatasetInfo } from '@jafari/maps';
import { useLang, useT } from '../i18n';
import { can } from '../lib/data';

export const datasetName = (d: DatasetInfo, lang: 'kk' | 'ru' | 'en') => d.names?.[lang] ?? d.names?.en ?? d.id;

/** Credits are links to the licence, as ODbL and the OSMF ask. */
export function Credits({ dataset }: { dataset: DatasetInfo }) {
  return dataset.attribution?.map((a, i) => (
    <span key={a.url}>
      {i > 0 && ', '}
      <a href={/^https?:/.test(a.url) ? a.url : undefined} target="_blank" rel="noopener noreferrer">
        {a.text}
      </a>
    </span>
  ));
}

export function DatasetFacts({ dataset: d }: { dataset: DatasetInfo }) {
  const t = useT();
  const lang = useLang();
  return (
    <>
      <dl className="facts facts--flush">
        <div className="fact">
          <dt>{t.view.dataset}</dt>
          <dd>{datasetName(d, lang)}</dd>
        </div>
        <div className="fact">
          <dt>{t.data.version}</dt>
          <dd className="jm-num">{d.version}</dd>
        </div>
        <div className="fact">
          <dt>{t.data.source}</dt>
          <dd>
            <Credits dataset={d} />
          </dd>
        </div>
        <div className="fact">
          <dt>{t.data.has}</dt>
          <dd>
            {(['tiles', 'search', 'routing'] as const).map((c) => (
              <span key={c} className="cap">
                {t.data.capabilities[c]}
                {!can(d, c) && <span className="muted">, {t.data.missing}</span>}
              </span>
            ))}
          </dd>
        </div>
      </dl>
      <p className="muted small">{t.data.odbl}</p>
    </>
  );
}
