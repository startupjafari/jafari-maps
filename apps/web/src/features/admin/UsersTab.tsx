import { Button, ConfirmDialog, Dialog, Note, PasswordField, Select, Switch, TextField, toast } from '@jafari/maps-ui';
import { Pencil, Trash2, UserPlus } from 'lucide-react';
import { useState } from 'react';
import { t as dict, useT } from '../../i18n';
import { api } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { type Role, type User, useSession } from '../../lib/session';
import { Failure } from '../search/SearchSheet';
import { Table, TableSkeleton } from './Table';

interface Row extends User {
  disabled: boolean;
  created: string;
  last_login: string | null;
}
const rejectWith = (e: unknown) => Promise.reject(new Error(explain(e).title));

export function UsersTab() {
  const t = useT();
  const f = useFormat();
  const u = t.admin.users;
  const me = useSession((s) => s.user)!;
  const { data, error, reload } = useLoad('users', (signal) => api<Row[]>('/users', { signal }), { keep: true });
  const [edit, setEdit] = useState<Row | 'new' | null>(null);
  const [remove, setRemove] = useState<Row | null>(null);
  // The server's rule (Role::manages): owners manage everyone, admins only lower roles.
  const manages = (r: Row) => me.role === 'owner' || r.role === 'editor' || r.role === 'viewer';
  if (error) return <Failure error={error} retry={reload} />;
  if (!data) return <TableSkeleton />;
  return (
    <>
      <div className="admin__tools">
        <span className="muted">{u.count(data.length)}</span>
        <Button variant="primary" icon={UserPlus} onClick={() => setEdit('new')}>
          {u.add}
        </Button>
      </div>
      <Table
        label={t.admin.tabs.users}
        rows={data}
        rowKey={(r) => r.id}
        columns={[
          {
            key: 'name',
            label: u.name,
            cell: (r) => (
              <>
                <b>{r.name}</b> {r.id === me.id && <span className="muted">({u.you})</span>}
                {r.disabled && <span className="tag tag--danger">{u.disabled}</span>}
                {r.origin === 'ldap' && <span className="tag tag--accent">{u.ldap}</span>}
                {r.totp && <span className="tag tag--accent">{u.totp}</span>}
              </>
            ),
          },
          { key: 'login', label: u.login, cell: (r) => r.login },
          { key: 'role', label: u.role, word: true, cell: (r) => t.auth.roles[r.role] },
          { key: 'last', label: u.lastLogin, num: true, cell: (r) => (r.last_login ? f.date(r.last_login, true) : u.never) },
          { key: 'created', label: u.created, num: true, cell: (r) => <span className="line">{f.date(r.created)}</span> },
        ]}
        actions={(r) =>
          manages(r) && (
            <>
              <Button icon={Pencil} aria-label={`${t.app.edit}: ${r.name}`} onClick={() => setEdit(r)}>
                {t.app.edit}
              </Button>
              {r.id !== me.id && (
                <Button variant="danger" icon={Trash2} aria-label={`${t.app.delete}: ${r.name}`} onClick={() => setRemove(r)}>
                  {t.app.delete}
                </Button>
              )}
            </>
          )
        }
      />
      {edit && (
        <UserDialog
          user={edit === 'new' ? null : edit}
          onClose={() => setEdit(null)}
          onSaved={() => {
            toast(edit === 'new' ? dict().admin.users.added : dict().admin.users.changed);
            setEdit(null);
            reload();
          }}
        />
      )}
      {remove && (
        <ConfirmDialog
          title={u.delete}
          text={u.deleteText(remove.name)}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onClose={() => setRemove(null)}
          onConfirm={() => api(`/users/${remove.id}`, { method: 'DELETE' }).then(reload, rejectWith)}
        />
      )}
    </>
  );
}

function UserDialog({ user, onClose, onSaved }: { user: Row | null; onClose(): void; onSaved(): void }) {
  const t = useT();
  const u = t.admin.users;
  const me = useSession((s) => s.user)!;
  const [f, setF] = useState({ login: '', name: user?.name ?? '', role: user?.role ?? ('viewer' as Role), password: '', disabled: user?.disabled ?? false, totp: user?.totp ?? false });
  const ldap = user?.origin === 'ldap';
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const roles: Role[] = me.role === 'owner' ? ['viewer', 'editor', 'admin', 'owner'] : ['viewer', 'editor'];
  const weak = f.password !== '' && [...f.password].length < 12;
  return (
    <Dialog title={user ? user.name : u.add} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          if (weak) return setError(t.auth.passwordHint);
          setBusy(true);
          setError(null);
          try {
            if (user) {
              // Only what changed: a changed role or password ends the user's sessions.
              const body = {
                ...(f.name !== user.name && { name: f.name }),
                ...(f.role !== user.role && { role: f.role }),
                ...(f.disabled !== user.disabled && { disabled: f.disabled }),
                ...(f.password && { password: f.password }),
                ...(user.totp && !f.totp && { totp: false }),
              };
              if (Object.keys(body).length) await api(`/users/${user.id}`, { method: 'PATCH', body });
            } else await api('/users', { method: 'POST', body: { login: f.login.trim(), name: f.name.trim(), role: f.role, password: f.password } });
            onSaved();
          } catch (err) {
            setError(explain(err).title);
            setBusy(false);
          }
        }}
      >
        {ldap && <Note>{u.ldapNote}</Note>}
        <TextField label={u.name} value={f.name} required disabled={ldap} maxLength={100} onChange={(e) => setF({ ...f, name: e.target.value })} />
        {!user && (
          <TextField
            label={u.login}
            hint={t.auth.loginHint}
            value={f.login}
            required
            maxLength={64}
            autoCapitalize="none"
            autoComplete="off"
            spellCheck={false}
            onChange={(e) => setF({ ...f, login: e.target.value })}
          />
        )}
        {user?.id !== me.id && !ldap && (
          <div className="stack stack--tight">
            <Select label={u.role} value={f.role} options={roles.map((r) => ({ value: r, label: t.auth.roles[r] }))} onChange={(role) => setF({ ...f, role })} />
            <p className="jm-field__hint">{u.roleHint[f.role]}</p>
          </div>
        )}
        {!ldap && user?.id === me.id && <Note>{u.ownPassword}</Note>}
        {!ldap && user?.id !== me.id && (
          <PasswordField
            label={user ? u.reset : u.password}
            hint={user ? `${t.auth.passwordHint}, ${t.app.optional}` : t.auth.passwordHint}
            showLabel={t.auth.show}
            hideLabel={t.auth.hide}
            autoComplete="new-password"
            required={!user}
            value={f.password}
            onChange={(e) => setF({ ...f, password: e.target.value })}
          />
        )}
        {user?.totp && user.id !== me.id && <Switch label={u.totpLabel} hint={u.totpHint} checked={f.totp} onChange={(totp) => setF({ ...f, totp })} />}
        {user && user.id !== me.id && <Switch label={u.disabled} checked={f.disabled} onChange={(disabled) => setF({ ...f, disabled })} />}
        {error && (
          <p className="jm-field__error" role="alert">
            {error}
          </p>
        )}
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {t.app.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
