import { Button, ConfirmDialog, Dialog, Note, Select, State, Switch, TextField } from '@jafari/maps-ui';
import { Copy, KeyRound, Trash2 } from 'lucide-react';
import { useId, useState } from 'react';
import { useT } from '../../i18n';
import { api } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { copy } from '../../lib/share';
import { Failure } from '../search/SearchSheet';
import { Table, TableSkeleton } from './Table';

const SCOPES = ['tiles', 'search', 'routing', 'layers:read', 'layers:write', 'tracks:read', 'tracks:write'] as const;
type Days = '0' | '30' | '90' | '365';
type Scope = (typeof SCOPES)[number];
interface Key {
  id: string;
  name: string;
  prefix: string;
  scopes: Scope[];
  rate_per_min: number;
  allowed_origins: string[];
  expires_at: string | null;
  created: string;
  key?: string;
}

export function KeysTab() {
  const t = useT();
  const f = useFormat();
  const k = t.admin.keys;
  const { data, error, reload } = useLoad('keys', (signal) => api<Key[]>('/keys', { signal }), { keep: true });
  const [adding, setAdding] = useState(false);
  const [remove, setRemove] = useState<Key | null>(null);
  const [fresh, setFresh] = useState<Key | null>(null);
  if (error) return <Failure error={error} retry={reload} />;
  if (!data) return <TableSkeleton />;
  return (
    <>
      <div className="admin__tools">
        <span />
        <Button variant="primary" icon={KeyRound} onClick={() => setAdding(true)}>
          {k.add}
        </Button>
      </div>
      {!data.length ? (
        <State icon={KeyRound} title={k.empty} text={k.emptyText} />
      ) : (
        <Table
          label={t.admin.tabs.keys}
          rows={data}
          rowKey={(r) => r.id}
          columns={[
            {
              key: 'name',
              label: k.name,
              cell: (r) => (
                <>
                  <b>{r.name}</b> <code>{r.prefix}…</code>
                </>
              ),
            },
            { key: 'scopes', label: k.scopes, cell: (r) => r.scopes.map((s) => k.scope[s]).join(', ') },
            { key: 'rate', label: k.rate, num: true, cell: (r) => f.number(r.rate_per_min) },
            { key: 'origins', label: k.origins, cell: (r) => (r.allowed_origins.length ? r.allowed_origins.map((o) => <span key={o} className="line">{o}</span>) : k.serverOnly) },
            {
              key: 'expires',
              label: k.expires,
              num: true,
              cell: (r) => (!r.expires_at ? k.never : Date.parse(r.expires_at) < Date.now() ? <span className="tag tag--danger">{k.expired}</span> : f.date(r.expires_at)),
            },
          ]}
          actions={(r) => (
            <Button variant="danger" icon={Trash2} aria-label={`${k.revoke}: ${r.name}`} onClick={() => setRemove(r)}>
              {k.revoke}
            </Button>
          )}
        />
      )}
      {adding && (
        <KeyDialog
          onClose={() => setAdding(false)}
          onMade={(key) => {
            setAdding(false);
            setFresh(key);
            reload();
          }}
        />
      )}
      {fresh?.key && (
        <Dialog title={k.once} closeLabel={t.app.close} onClose={() => setFresh(null)}>
          <Note tone="warning">{k.onceText}</Note>
          <code className="secret">{fresh.key}</code>
          <div className="jm-dialog__foot">
            <Button icon={Copy} onClick={() => void copy(fresh.key!)}>
              {t.app.copy}
            </Button>
            <Button variant="primary" onClick={() => setFresh(null)}>
              {k.done}
            </Button>
          </div>
        </Dialog>
      )}
      {remove && (
        <ConfirmDialog
          title={k.revokeTitle}
          text={k.revokeText(remove.name)}
          confirm={k.revoke}
          cancel={t.app.cancel}
          onClose={() => setRemove(null)}
          onConfirm={() => api(`/keys/${remove.id}`, { method: 'DELETE' }).then(reload, (e: unknown) => Promise.reject(new Error(explain(e).title)))}
        />
      )}
    </>
  );
}

function KeyDialog({ onClose, onMade }: { onClose(): void; onMade(k: Key): void }) {
  const t = useT();
  const k = t.admin.keys;
  const id = useId();
  const [name, setName] = useState('');
  const [scopes, setScopes] = useState<Scope[]>(['tiles', 'search', 'routing']);
  const [rate, setRate] = useState('600');
  const [origins, setOrigins] = useState('');
  const [days, setDays] = useState<Days>('365');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog title={k.add} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!scopes.length) return setError(k.needScope);
          setBusy(true);
          setError(null);
          try {
            onMade(
              await api<Key>('/keys', {
                method: 'POST',
                body: {
                  name: name.trim(),
                  scopes,
                  rate_per_min: Number(rate),
                  allowed_origins: origins.split(/[\s,]+/).filter(Boolean),
                  expires_at: days === '0' ? null : new Date(Date.now() + Number(days) * 86_400_000).toISOString(),
                },
              }),
            );
          } catch (err) {
            const x = explain(err);
            setError([x.title, x.text].filter(Boolean).join('. '));
            setBusy(false);
          }
        }}
      >
        <TextField label={k.name} value={name} required maxLength={100} onChange={(e) => setName(e.target.value)} />
        <div>
          <span className="jm-field__label">{k.scopes}</span>
          {SCOPES.map((s) => (
            <Switch key={s} label={k.scope[s]} checked={scopes.includes(s)} onChange={(on) => setScopes(on ? [...scopes, s] : scopes.filter((x) => x !== s))} />
          ))}
        </div>
        <TextField label={k.rate} type="number" inputMode="numeric" min={1} max={100_000} required value={rate} onChange={(e) => setRate(e.target.value)} />
        <Select<Days>
          label={k.expires}
          value={days}
          onChange={setDays}
          options={[
            { value: '30', label: k.days(30) },
            { value: '90', label: k.days(90) },
            { value: '365', label: k.days(365) },
            { value: '0', label: k.never },
          ]}
        />
        <div className="jm-field">
          <label className="jm-field__label" htmlFor={id}>
            {k.origins}
          </label>
          <textarea id={id} className="jm-input" rows={2} value={origins} spellCheck={false} aria-describedby={`${id}h`} onChange={(e) => setOrigins(e.target.value)} />
          <p id={`${id}h`} className="jm-field__hint">
            {k.originsHint}
          </p>
        </div>
        {error && (
          <p className="jm-field__error" role="alert">
            {error}
          </p>
        )}
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {k.add}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
