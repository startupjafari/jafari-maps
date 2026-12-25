import { Button, Note, State, toast } from '@jafari/maps-ui';
import { ArrowLeft, ArrowRight, Download, FileUp, SearchX } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useLang, useT } from '../../i18n';
import { hubDict } from '../../i18n/hub';
import { type DatasetVersion, type HistoryEntry, startJob } from '../../lib/datacenter';
import { explain } from '../../lib/errors';
import { canInstall, type HubItem, isSource, itemOfPackage, licenseName, licensesOf, madeFrom, partOfId } from '../../lib/hub';
import { go } from '../../lib/nav';
import { anyName, sourceName } from '../../lib/sources';
import { History } from '../admin/data/History';
import { leadTo } from '../admin/data/landing';
import { Layers } from '../admin/data/Layers';
import { Versions } from '../admin/data/Versions';
import { Link } from '../admin/sources/parts';
import { type Around, DateCell, reasonText, SizeCell, StateTag, titleOf, VersionCell } from './parts';
import { hubUi } from './store';

interface Props {
  id: string;
  around: Around;
  history: readonly HistoryEntry[];
  manageable: boolean;
  onInstall(i: HubItem): void;
  onChange(): Promise<void>;
}

/** One entry: what it is, and the versions of it with the way back, which are those of the updates and of the sources. */
export function HubPage({ id, around, history, manageable, onInstall, onChange }: Props) {
  const t = useT();
  const lang = useLang();
  const c = hubDict[lang];
  const head = useRef<HTMLHeadingElement>(null);
  const back = () => hubUi.set({ open: null });
  useEffect(() => {
    head.current?.focus({ preventScroll: true });
    head.current?.closest('.jm-dialog__body')?.scrollTo(0, 0);
  }, []);
  const i = around.hub.items.find((x) => x.id === id);
  if (!i) return <State icon={SearchX} title={c.gone} text={c.goneText} action={<Button onClick={back}>{c.back}</Button>} />;

  const own = partOfId(id);
  const source = isSource(i) ? around.sources.find((s) => s.definition.id === own) : undefined;
  const pack = around.packages.find((p) => itemOfPackage(p) === id && String(p.version) === i.version);
  const versions = i.kind === 'layer' ? [] : around.datasets.filter((d) => d.id === own);
  const layers = new Set(pack?.layers?.map((l) => (typeof l === 'string' ? l : l.source)));
  const about = source && anyName(source.definition.about, lang);
  const why = reasonText(t, c, i, around);
  const made = source ? [] : madeFrom(i, around.datasets, around.packages);
  const past = history.filter((h) => (i.kind === 'layer' ? (source ? h.target === own : layers.has(h.target)) : h.target === own));
  const names = (x: string) => anyName(around.sources.find((s) => s.definition.id === x)?.definition.names, lang, x === own ? titleOf(i, lang) : x);
  const verify = async (v: DatasetVersion) => {
    try {
      await startJob({ kind: 'verify', dataset: v.id, version: v.version });
      toast(t.admin.center.started);
      await onChange();
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    }
  };
  return (
    <>
      <div className="source__head">
        <Button variant="ghost" icon={ArrowLeft} onClick={back}>
          {c.back}
        </Button>
        <h2 ref={head} tabIndex={-1}>
          {titleOf(i, lang)}
        </h2>
        <p className="muted">
          {c.kind[i.kind]}, <code>{own}</code> <StateTag item={i} />
        </p>
        {about && <p className="source__about">{about}</p>}
      </div>
      {why && <Note tone={i.state === 'unavailable' ? 'warning' : 'info'}>{why}</Note>}
      {manageable && (canInstall(i) || i.reason === 'not_offered') && (
        <div className="settings__buttons">
          {canInstall(i) ? (
            <Button variant="primary" icon={Download} onClick={() => onInstall(i)}>
              {i.state === 'available' ? c.install : c.update}
            </Button>
          ) : (
            <Button icon={FileUp} onClick={() => leadTo('dc-packages')}>
              {c.carry}
            </Button>
          )}
        </div>
      )}
      <dl className="summary">
        <div>
          <dt>{c.version}</dt>
          <dd className="jm-num">
            <VersionCell item={i} />
          </dd>
        </div>
        <div>
          <dt>{c.dated}</dt>
          <dd className="jm-num">
            <DateCell item={i} around={around} />
          </dd>
        </div>
        <div>
          <dt>{c.size}</dt>
          <dd className="jm-num">
            <SizeCell item={i} />
          </dd>
        </div>
        <div>
          <dt>{c.origin}</dt>
          <dd>{c.origins[i.origin ?? 'none']}</dd>
        </div>
        <div className="hub__wide">
          <dt>{t.admin.center.licences}</dt>
          <dd>
            {source ? (
              <span>
                {source.definition.license.attribution}: <Link href={source.definition.license.url}>{licenseName(source.definition.license.id)}</Link>
              </span>
            ) : made.length ? (
              made.map((s) => (
                <span key={s.id}>
                  {sourceName(s.id)} <span className="jm-num">{s.version}</span>: <Link href={s.url}>{licensesOf(s.license).map(licenseName).join(', ')}</Link>
                </span>
              ))
            ) : (
              licensesOf(i.license).map(licenseName).join(', ') || '—'
            )}
          </dd>
        </div>
      </dl>
      {i.kind !== 'layer' && (
        <section className="block" aria-labelledby="hub-versions">
          <div className="block__head">
            <h2 id="hub-versions">{c.versions}</h2>
            {i.kind === 'terrain' && <p className="muted">{c.versionsMap}</p>}
          </div>
          {versions.length ? <Versions list={versions} onChange={onChange} onVerify={verify} onJob={() => void onChange()} /> : <p className="muted empty">{c.versionsNone}</p>}
        </section>
      )}
      {source && (
        <section className="block" aria-labelledby="hub-source">
          <div className="block__head">
            <h2 id="hub-source">{c.source}</h2>
            <p className="muted">{c.sourceText}</p>
          </div>
          <Button icon={ArrowRight} onClick={() => go({ admin: 'sources', source: own })}>
            {t.admin.sources.open}
          </Button>
        </section>
      )}
      {i.kind === 'layer' && !source && (
        <section className="block" aria-labelledby="hub-layers">
          <div className="block__head">
            <h2 id="hub-layers">{c.layers}</h2>
            <p className="muted">{c.layersText}</p>
          </div>
          {around.sources.some((s) => s.current && layers.has(s.definition.id)) ? <Layers list={around.sources.filter((s) => layers.has(s.definition.id))} /> : <p className="muted empty">{c.layersNone}</p>}
        </section>
      )}
      <section className="block" aria-labelledby="hub-history">
        <h2 id="hub-history">{t.admin.updates.history}</h2>
        <History list={past} name={names} />
      </section>
    </>
  );
}
