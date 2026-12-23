import { Button, ConfirmDialog, IconButton, State, toast } from '@jafari/maps-ui';
import { Database, FileText, PackagePlus, ShieldCheck, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { can, datasets, loadDatasets, useDataset } from '../../../lib/data';
import { activate, type DatasetVersion, deleteVersion } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import { go } from '../../../lib/nav';
import { sourceName } from '../../../lib/sources';
import { useStore } from '../../../lib/store';
import { Table } from '../Table';
import { type Contents, ContentsDialog, ExportDialog } from './dialogs';
import { nameOf } from './parts';

export const reject = (e: unknown) => {
  const { title, text } = explain(e);
  return Promise.reject(new Error([title, text].filter(Boolean).join('. ')));
};

export function Versions({ list, onChange, onVerify, onJob }: { list: readonly DatasetVersion[]; onChange(): Promise<void>; onVerify(v: DatasetVersion): Promise<void>; onJob(): void }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.center;
  const open = useDataset();
  const served = useStore(datasets, (s) => s.list);
  const [contents, setContents] = useState<Contents | null>(null);
  const [ask, setAsk] = useState<{ what: 'activate' | 'delete' | 'export'; v: DatasetVersion } | null>(null);
  const [checking, setChecking] = useState<string | null>(null);
  if (!list.length) return <State icon={Database} title={d.noDatasets} text={d.noDatasetsText} />;

  const sets = [...new Set(list.map((v) => v.id))].map((id) => {
    const versions = list.filter((v) => v.id === id).sort((a, b) => Date.parse(b.created) - Date.parse(a.created) || b.version.localeCompare(a.version));
    return { id, versions, current: versions.find((v) => v.current) };
  });
  const older = (v: DatasetVersion) => {
    const c = list.find((x) => x.id === v.id && x.current);
    return !!c && Date.parse(v.created) < Date.parse(c.created);
  };
  const label = (v: DatasetVersion) => `${nameOf(v.names, lang, v.id)} ${v.version}`;
  return (
    <>
      {sets.map(({ id, versions }) => {
        const shown = served?.find((x) => x.id === id);
        return (
          <section key={id} className="dataset" aria-label={nameOf(versions[0]!.names, lang, id)}>
            <div className="admin__tools">
              <h3>
                {nameOf(versions[0]!.names, lang, id)} <code>{id}</code>
              </h3>
              {shown?.id === open?.id ? (
                <span className="muted">{t.admin.data.active}</span>
              ) : (
                shown &&
                can(shown, 'tiles') && (
                  <Button
                    onClick={() => {
                      datasets.set({ current: shown });
                      go({ admin: null, dataset: shown.id, camera: null });
                    }}
                  >
                    {t.admin.data.open}
                  </Button>
                )
              )}
            </div>
            <Table
              label={`${d.datasets}: ${nameOf(versions[0]!.names, lang, id)}`}
              rows={versions}
              rowKey={(v) => v.version}
              columns={[
                {
                  key: 'version',
                  label: d.version,
                  num: true,
                  cell: (v) => (
                    <span className="line">
                      <b>{v.version}</b>
                      {v.current && <span className="tag tag--accent">{d.current}</span>}
                    </span>
                  ),
                },
                { key: 'created', label: d.created, num: true, cell: (v) => <span className="line">{f.date(v.created)}</span> },
                { key: 'size', label: d.size, num: true, cell: (v) => <span className="line">{f.bytes(v.bytes)}</span> },
                { key: 'sources', label: t.admin.data.sources, cell: (v) => [...new Set(v.sources.map((s) => sourceName(s.id)))].join(', ') || '—' },
              ]}
              actions={(v) => (
                <>
                  <Button disabled={v.current} aria-label={`${older(v) ? d.rollback : d.activate}: ${label(v)}`} onClick={() => setAsk({ what: 'activate', v })}>
                    {older(v) ? d.rollback : d.activate}
                  </Button>
                  <IconButton label={`${d.contents}: ${label(v)}`} icon={FileText} onClick={() => setContents({ title: label(v), files: v.files, sources: v.sources })} />
                  <IconButton
                    label={`${d.verify}: ${label(v)}`}
                    icon={ShieldCheck}
                    disabled={checking === label(v)}
                    onClick={async () => {
                      setChecking(label(v));
                      await onVerify(v);
                      setChecking(null);
                    }}
                  />
                  <IconButton label={`${d.export}: ${label(v)}`} icon={PackagePlus} onClick={() => setAsk({ what: 'export', v })} />
                  <IconButton label={`${t.app.delete}: ${label(v)}`} icon={Trash2} disabled={v.current} onClick={() => setAsk({ what: 'delete', v })} />
                </>
              )}
            />
          </section>
        );
      })}
      <p className="muted small">{d.keepNote}</p>
      {contents && <ContentsDialog contents={contents} onClose={() => setContents(null)} />}
      {ask?.what === 'export' && (
        <ExportDialog
          version={ask.v}
          others={list.filter((x) => x.id === ask.v.id && x.version !== ask.v.version)}
          onClose={() => setAsk(null)}
          onStarted={() => {
            setAsk(null);
            onJob();
          }}
        />
      )}
      {ask?.what === 'activate' && (
        <ConfirmDialog
          safe
          title={older(ask.v) ? d.rollbackTitle(ask.v.version) : d.activateTitle(ask.v.version)}
          text={d.activateText}
          confirm={older(ask.v) ? d.rollback : d.activate}
          cancel={t.app.cancel}
          onClose={() => setAsk(null)}
          onConfirm={() =>
            activate(ask.v.id, ask.v.version).then(async () => {
              toast(d.activated(ask.v.version));
              await onChange();
              // The map under this page still shows the version it was opened with.
              void loadDatasets(open?.id ?? null);
            }, reject)
          }
        />
      )}
      {ask?.what === 'delete' && (
        <ConfirmDialog
          title={d.deleteVersion(ask.v.version)}
          text={`${label(ask.v)}. ${d.deleteVersionText(f.bytes(ask.v.bytes))}`}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onClose={() => setAsk(null)}
          onConfirm={() =>
            deleteVersion(ask.v.id, ask.v.version).then(() => {
              toast(d.deleted);
              return onChange();
            }, reject)
          }
        />
      )}
    </>
  );
}
