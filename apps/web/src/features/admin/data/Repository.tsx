import { Button, ConfirmDialog, Note, toast } from '@jafari/maps-ui';
import { KeyRound, RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { deleteUpdatesToken, isLive, type Job, putUpdatesToken, type RepoPackage, startJob, type Updates } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import type { ServerMode } from '../../../lib/session';
import { anyName } from '../../../lib/sources';
import { KeyDialog } from '../sources/KeyDialog';
import { Table } from '../Table';
import { problem } from './parts';
import { reject } from './Versions';

interface Props {
  updates: Updates;
  mode: ServerMode;
  /** Name of a source, if this server knows it. */
  name(id: string): string;
  jobs: readonly Job[];
  onCheck(): Promise<void>;
  onJob(): void;
  onPreview(file: string): void;
}

/** Packages of the trusted repository. Without one there is nothing to press, only what to do instead. */
export function Repository({ updates: r, mode, name, jobs, onCheck, onJob, onPreview }: Props) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const u = t.admin.updates;
  const c = t.admin.center;
  const [busy, setBusy] = useState<string | null>(null);
  const [ask, setAsk] = useState<'token' | 'drop-token' | null>(null);
  if (!r.configured) return <Note>{mode === 'air-gapped' ? u.carry : u.noRepository}</Note>;
  const list = [...(r.packages ?? [])].sort((a, b) => Number(a.state === 'installed') - Number(b.state === 'installed') || Date.parse(b.packed) - Date.parse(a.packed));
  const label = (p: RepoPackage) => (p.kind === 'layers' ? u.kindLayers : anyName(p.names, lang, p.id));
  const inside = (p: RepoPackage) => (p.layers ?? []).map((l) => (typeof l === 'string' ? name(l) : anyName(l.names, lang, l.source))).join(', ');
  return (
    <div className="stack">
      <div className="admin__tools">
        <p className="muted">
          {r.url && <code>{r.url}</code>} {r.checked && <span className="jm-num">{u.checked(f.date(r.checked, true))}</span>}
        </p>
        <Button
          icon={RefreshCw}
          loading={busy === 'check'}
          onClick={async () => {
            setBusy('check');
            await onCheck();
            setBusy(null);
          }}
        >
          {u.check}
        </Button>
      </div>
      {r.error && (
        <div role="alert">
          <Note tone="warning">
            {u.repositoryFailed} {problem(t, r.error === 'bad_signature' || r.error === 'untrusted' ? 'repository_signature' : r.error)}
          </Note>
        </div>
      )}
      <div className="admin__tools">
        <p className="muted">
          {u.token}: {r.token ? u.tokenSet : u.tokenNone}
        </p>
        <span className="settings__buttons">
          <Button icon={KeyRound} onClick={() => setAsk('token')}>
            {r.token ? u.tokenReplace : u.tokenEnter}
          </Button>
          {r.token && <Button onClick={() => setAsk('drop-token')}>{u.tokenDrop}</Button>}
        </span>
      </div>
      {ask === 'token' && (
        <KeyDialog
          title={u.token}
          label={u.token}
          hint={u.tokenHint}
          onSave={putUpdatesToken}
          onClose={() => setAsk(null)}
          onSaved={() => {
            setAsk(null);
            toast(u.tokenSaved);
            void onCheck();
          }}
        />
      )}
      {ask === 'drop-token' && (
        <ConfirmDialog title={u.tokenDelete} text={u.tokenDeleteText} confirm={t.app.delete} cancel={t.app.cancel} onClose={() => setAsk(null)} onConfirm={() => deleteUpdatesToken().then(onCheck, reject)} />
      )}
      {!list.length ? (
        !r.error && <p className="muted empty">{u.upToDate}</p>
      ) : (
        <Table
          label={u.available}
          rows={list}
          rowKey={(p) => p.file}
          columns={[
            {
              key: 'package',
              label: c.package,
              cell: (p) => (
                <>
                  <b className="line">
                    {label(p)} {p.version}
                  </b>
                  <code>{p.file}</code>
                  {inside(p) && <span className="line muted wrap">{inside(p)}</span>}
                </>
              ),
            },
            {
              key: 'kind',
              label: c.kind,
              cell: (p) => (
                <>
                  {p.base === null ? c.full : c.addition(String(p.base))}
                  {p.state === 'needs_base' && <span className="line warning">{c.needsFirst(String(p.base))}</span>}
                </>
              ),
            },
            { key: 'packed', label: u.packed, num: true, cell: (p) => <span className="line">{f.date(p.packed, true)}</span> },
            { key: 'size', label: c.size, num: true, cell: (p) => <span className="line">{f.bytes(p.bytes)}</span> },
          ]}
          actions={(p) => {
            if (p.state === 'downloaded')
              return (
                <Button variant="primary" aria-label={`${u.review}: ${p.file}`} onClick={() => onPreview(p.file)}>
                  {u.review}
                </Button>
              );
            if (p.state === 'installed') return <span className="muted">{c.installed}</span>;
            const going = jobs.some((j) => j.kind === 'download' && j.target === p.file && (isLive(j) || j.state === 'paused'));
            return (
              <Button
                loading={busy === p.file}
                disabled={going || p.state === 'needs_base'}
                aria-label={`${going ? u.downloading : u.download}: ${p.file}`}
                onClick={async () => {
                  setBusy(p.file);
                  try {
                    await startJob({ kind: 'download', package: p.file });
                    onJob();
                  } catch (e) {
                    toast(explain(e).title, { tone: 'error' });
                  }
                  setBusy(null);
                }}
              >
                {going ? u.downloading : u.download}
              </Button>
            );
          }}
        />
      )}
    </div>
  );
}
