import { Button, ConfirmDialog, Dialog, Note, PasswordField, Select, State, Status, Switch, TextField, toast } from '@jafari/maps-ui';
import { Pencil, Plus, Send, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../i18n';
import { channelsDict } from '../../i18n/channels';
import { api } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import type { Level } from '../command/model';
import { Failure } from '../search/SearchSheet';
import { Table, TableSkeleton } from './Table';

type Kind = 'telegram' | 'email' | 'webhook';
type Lang = 'kk' | 'ru' | 'en';
type Security = 'tls' | 'starttls' | 'none';
interface Target {
  kind: Kind;
  internal: boolean;
  chats?: number[];
  api?: string | null;
  host?: string;
  port?: number;
  security?: Security;
  login?: string | null;
  from?: string;
  to?: string[];
  people?: string[];
  /** Scheme and host of a webhook: the rest of its address may be a key. */
  server?: string;
}
interface Channel {
  id: string;
  name: string;
  enabled: boolean;
  lang: Lang;
  alerts: boolean;
  severity: Level;
  drills: boolean;
  to: Target;
  waiting: number;
  sent: string | null;
  failed: { at: string; error: string } | null;
}
const said = (e: unknown) => {
  const x = explain(e);
  return [x.title, x.text].filter(Boolean).join('. ');
};
const place = (t: Target) => (t.kind === 'telegram' ? t.chats?.join(', ') : t.kind === 'email' ? [...(t.to ?? []), ...(t.people ?? []).map((d) => `@${d}`)].join(', ') : t.server);

/** Where warnings go outside of the map. A new channel is off, and what it was given as a key is never shown again. */
export function ChannelsTab() {
  const t = useT();
  const f = useFormat();
  const w = channelsDict[useLang()];
  const { data, error, reload } = useLoad('channels', (signal) => api<Channel[]>('/channels', { signal }), { keep: true });
  const [open, setOpen] = useState<Channel | 'new' | null>(null);
  const [remove, setRemove] = useState<Channel | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  if (error) return <Failure error={error} retry={reload} />;
  if (!data) return <TableSkeleton />;
  const run = async (c: Channel, what: () => Promise<unknown>) => {
    setBusy(c.id);
    try {
      await what();
      reload();
    } catch (e) {
      toast(said(e), { tone: 'error' });
    } finally {
      setBusy(null);
    }
  };
  const attempt = async (c: Channel) => {
    const { results } = await api<{ results: { error: string | null }[] }>(`/channels/${c.id}/test`, { method: 'POST' });
    const bad = results.find((r) => r.error);
    toast(bad ? w.testFailed(bad.error!) : w.tested, bad ? { tone: 'error' } : undefined);
  };
  const when = (s: string) => f.date(s, true);
  return (
    <>
      <div className="admin__tools">
        <p className="muted small">{w.intro}</p>
        <Button variant="primary" icon={Plus} onClick={() => setOpen('new')}>
          {w.add}
        </Button>
      </div>
      {!data.length ? (
        <State icon={Send} title={w.empty} text={w.emptyText} />
      ) : (
        <Table
          label={w.tab}
          rows={data}
          rowKey={(c) => c.id}
          columns={[
            { key: 'name', label: w.name, cell: (c) => (<><b>{c.name}</b><span className="line muted">{w.kinds[c.to.kind]}: {place(c.to)}</span></>) },
            { key: 'what', label: w.level, cell: (c) => [c.alerts && w.levels[c.severity], c.drills && w.drills].filter(Boolean).join(', ') || '—' },
            {
              key: 'state', label: w.on,
              cell: (c) => (
                <>
                  <Switch label={c.enabled ? w.enabled : w.disabled} checked={c.enabled} onChange={(enabled) => void run(c, () => api(`/channels/${c.id}`, { method: 'PATCH', body: { enabled } }))} />
                  {c.waiting > 0 && <span className="line muted small">{w.waiting(f.number(c.waiting))}</span>}
                  {c.sent && <span className="line muted small">{w.sent(when(c.sent))}</span>}
                  {c.failed && <Status tone="danger">{w.failed(when(c.failed.at), c.failed.error)}</Status>}
                </>
              ),
            },
          ]}
          actions={(c) => (
            <>
              <Button icon={Send} loading={busy === c.id} onClick={() => void run(c, () => attempt(c))}>
                {w.test}
              </Button>
              <Button icon={Pencil} aria-label={`${w.edit}: ${c.name}`} onClick={() => setOpen(c)}>
                {t.app.edit}
              </Button>
              <Button variant="danger" icon={Trash2} aria-label={`${w.remove}: ${c.name}`} onClick={() => setRemove(c)}>
                {w.remove}
              </Button>
            </>
          )}
        />
      )}
      {open && (
        <ChannelDialog
          old={open === 'new' ? null : open}
          onClose={() => setOpen(null)}
          onSaved={() => {
            setOpen(null);
            toast(w.saved);
            reload();
          }}
        />
      )}
      {remove && (
        <ConfirmDialog title={w.removeTitle} text={w.removeText(remove.name)} confirm={w.remove} cancel={t.app.cancel} onClose={() => setRemove(null)} onConfirm={() => api(`/channels/${remove.id}`, { method: 'DELETE' }).then(reload, (e: unknown) => Promise.reject(new Error(said(e))))} />
      )}
    </>
  );
}

const parts = (s: string) => s.split(/[\s,;]+/).filter(Boolean);

function ChannelDialog({ old, onClose, onSaved }: { old: Channel | null; onClose(): void; onSaved(): void }) {
  const t = useT();
  const lang = useLang();
  const w = channelsDict[lang];
  const to = old?.to;
  const [f, setF] = useState({
    name: old?.name ?? '', lang: old?.lang ?? (lang as Lang), alerts: old?.alerts ?? true, severity: old?.severity ?? ('warning' as Level), drills: old?.drills ?? false, kind: to?.kind ?? ('telegram' as Kind), internal: to?.internal ?? false,
    token: '', chats: to?.chats?.join(', ') ?? '', api: to?.api ?? '', host: to?.host ?? '', port: String(to?.port ?? 465), security: to?.security ?? ('tls' as Security), login: to?.login ?? '', password: '', from: to?.from ?? '', to: to?.to?.join(', ') ?? '', people: to?.people?.join(', ') ?? '', url: '', secret: '',
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = (patch: Partial<typeof f>) => (setF({ ...f, ...patch }), setError(null));
  const text = (k: 'name' | 'chats' | 'api' | 'host' | 'port' | 'login' | 'from' | 'to' | 'people' | 'url') => ({ value: f[k], spellCheck: false, onChange: (e: { target: { value: string } }) => set({ [k]: e.target.value }) });
  const key = (k: 'token' | 'password' | 'secret', hint?: string) => ({ value: f[k], hint: [hint, old && w.keep].filter(Boolean).join(' ') || undefined, autoComplete: 'off', showLabel: t.auth.show, hideLabel: t.auth.hide, onChange: (e: { target: { value: string } }) => set({ [k]: e.target.value }) });
  const given = (s: string) => s.trim() || undefined;
  const target = () => {
    const common = { kind: f.kind, internal: f.internal };
    if (f.kind === 'telegram') return { ...common, token: given(f.token), chats: parts(f.chats).map(Number), api: f.internal ? given(f.api) : undefined };
    if (f.kind === 'email') return { ...common, host: f.host.trim(), port: Number(f.port), security: f.security, login: given(f.login), password: f.password || undefined, from: f.from.trim(), to: parts(f.to), people: parts(f.people) };
    return { ...common, url: given(f.url), secret: given(f.secret) };
  };
  const submit = async () => {
    if (f.kind === 'telegram' && !parts(f.chats).every((s) => Number.isSafeInteger(Number(s)))) return setError(w.bad);
    setBusy(true);
    try {
      const body = { name: f.name.trim(), lang: f.lang, alerts: f.alerts, severity: f.severity, drills: f.drills, to: target(), ...(!old && { offset_minutes: -new Date().getTimezoneOffset() }) };
      await api(old ? `/channels/${old.id}` : '/channels', { method: old ? 'PATCH' : 'POST', body });
      onSaved();
    } catch (e) {
      setError(said(e));
      setBusy(false);
    }
  };
  const options = <K extends string>(d: Record<K, string>) => (Object.keys(d) as K[]).map((value) => ({ value, label: d[value] }));
  return (
    <Dialog title={old ? w.edit : w.add} closeLabel={t.app.close} onClose={onClose}>
      <form className="stack" onSubmit={(e) => (e.preventDefault(), void submit())}>
        {!old && <Select<Kind> label={w.kind} value={f.kind} onChange={(kind) => set({ kind })} options={options(w.kinds)} />}
        <TextField label={w.name} required maxLength={120} {...text('name')} />
        {f.kind === 'telegram' && (
          <>
            <PasswordField label={w.token} required={!old} {...key('token', w.tokenHint)} />
            <TextField label={w.chats} hint={w.chatsHint} required {...text('chats')} />
            {f.internal && <TextField label={w.url} required placeholder="https://" {...text('api')} />}
          </>
        )}
        {f.kind === 'email' && (
          <>
            <TextField label={w.host} required {...text('host')} />
            <TextField label={w.port} type="number" min={1} max={65535} required {...text('port')} />
            <Select<Security> label={w.security} value={f.security} onChange={(security) => set({ security })} options={options(w.securities)} />
            <TextField label={w.login} autoComplete="off" {...text('login')} />
            <PasswordField label={w.password} {...key('password')} />
            <TextField label={w.from} type="email" required {...text('from')} />
            <TextField label={w.to} hint={w.toHint} {...text('to')} />
            <TextField label={w.people} hint={w.peopleHint} {...text('people')} />
          </>
        )}
        {f.kind === 'webhook' && (
          <>
            <TextField label={w.url} type="url" required={!old} placeholder={to?.server ?? 'https://'} hint={old ? w.keep : undefined} {...text('url')} />
            <PasswordField label={w.secret} {...key('secret', w.secretHint)} />
          </>
        )}
        <Switch label={w.internal} checked={f.internal} onChange={(internal) => set({ internal })} />
        <p className="muted small">{w.internalHint}</p>
        <Select<Lang> label={w.lang} value={f.lang} onChange={(l) => set({ lang: l })} options={options(w.langs)} />
        <Switch label={w.alerts} checked={f.alerts} onChange={(alerts) => set({ alerts })} />
        {f.alerts && <Select<Level> label={w.level} value={f.severity} onChange={(severity) => set({ severity })} options={options(w.levels)} />}
        <Switch label={w.drills} checked={f.drills} onChange={(drills) => set({ drills })} />
        {f.drills && <p className="muted small">{w.drillsHint}</p>}
        {error && <Note tone="warning">{error}</Note>}
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {w.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
