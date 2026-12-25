import { Button, Dialog, Note, Select, Skeleton, Switch, toast } from '@jafari/maps-ui';
import { useState } from 'react';
import { useT } from '../../i18n';
import { api } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { isAdmin, type User, useSession } from '../../lib/session';
import { fail } from './actions';
import type { Dict } from '../../i18n/ru';
import type { LayerAccess } from './layers';

const RANK = { viewer: 0, editor: 1, admin: 2, owner: 3 } as const;

interface Props {
  /** Whose access it is. */
  name: string;
  /** Null: seen by everyone who sees the map. */
  access: LayerAccess | null | undefined;
  /** Offers to open it to everyone who sees the map; then `save` may get null. */
  everyone?: boolean;
  /** For what is not a layer. */
  words?: Partial<Dict['layers']['access']>;
  save(access: LayerAccess | null): Promise<unknown>;
  onClose(): void;
}
type Choice = LayerAccess['role'] | 'everyone';

export function AccessDialog({ name, access, everyone, words, save, onClose }: Props) {
  const t = useT();
  const a = { ...t.layers.access, ...words };
  const me = useSession((s) => s.user)!;
  const [role, setRole] = useState<Choice>(access?.role ?? (everyone ? 'everyone' : 'viewer'));
  const [users, setUsers] = useState<string[] | null>(access?.users ?? null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The list of people is for administrators; an editor sees how many there are.
  const admin = isAdmin(me);
  const people = useLoad(admin ? 'layer-people' : null, (signal) => api<(User & { disabled: boolean })[]>('/users', { signal }));
  // Nobody can shut themselves out by a role: the choice ends at one's own.
  const roles = (['viewer', 'editor', 'admin'] as const).filter((r) => RANK[r] <= RANK[me.role]);
  // Those the role lets in; owners see everything anyway.
  const eligible = people.data?.filter((u) => role !== 'everyone' && u.role !== 'owner' && !u.disabled && RANK[u.role] >= RANK[role]) ?? [];
  const listed = role === 'everyone' ? null : users;
  const chosen = listed && people.data ? listed.filter((id) => eligible.some((u) => u.id === id)) : listed;
  return (
    <Dialog title={`${a.title}: ${name}`} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          if (chosen && !chosen.length) return setError(a.nobody);
          setBusy(true);
          try {
            await save(role === 'everyone' ? null : { role, users: chosen });
            toast(a.saved);
            onClose();
          } catch (err) {
            fail(err);
            setBusy(false);
          }
        }}
      >
        <Select<Choice>
          label={a.title}
          value={role}
          options={[...(everyone ? [{ value: 'everyone' as const, label: t.admin.sources.everyone }] : []), ...roles.map((r) => ({ value: r, label: a.role[r] }))]}
          onChange={setRole}
        />
        {role === 'everyone' && access && (
          <div role="status">
            <Note tone="warning">{t.admin.sources.publicHint}</Note>
          </div>
        )}
        {!admin && users && <Note>{a.listed(users.length)}</Note>}
        {admin && role !== 'everyone' && (
          <Switch
            label={a.only}
            hint={a.onlyHint}
            checked={!!users}
            onChange={(on) => {
              setError(null);
              setUsers(on ? (access?.users ?? (me.role === 'owner' ? [] : [me.id])) : null);
            }}
          />
        )}
        {admin && listed && (
          <div role="group" aria-label={a.people}>
            {people.error ? (
              <p className="jm-field__error">{explain(people.error).title}</p>
            ) : !people.data ? (
              <Skeleton height={44} />
            ) : (
              eligible.map((u) => (
                <Switch
                  key={u.id}
                  label={u.name}
                  hint={`${u.login}, ${t.auth.roles[u.role]}`}
                  checked={listed.includes(u.id)}
                  // The server refuses an access without the one who sets it.
                  disabled={u.id === me.id && listed.includes(u.id)}
                  onChange={(on) => {
                    setError(null);
                    setUsers(on ? [...listed, u.id] : listed.filter((x) => x !== u.id));
                  }}
                />
              ))
            )}
          </div>
        )}
        <p className="muted small">{a.owners}</p>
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
