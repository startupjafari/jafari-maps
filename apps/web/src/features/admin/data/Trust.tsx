import { Button, Dialog, IconButton, Note, PasswordField, TextField, toast } from '@jafari/maps-ui';
import { KeyRound, Trash2 } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { useT } from '../../../i18n';
import { ApiError } from '../../../lib/api';
import { distrustKey, readKey, trustKey, type TrustedKey } from '../../../lib/datacenter';
import { useSession } from '../../../lib/session';
import { TextArea } from '../sources/fields';
import { FormError, sentence } from '../sources/parts';
import { Table } from '../Table';

/** Whose packages are accepted. Only an owner changes it, with the password. */
export function Trust({ keys, onChange }: { keys: readonly TrustedKey[]; onChange(): Promise<void> }) {
  const t = useT();
  const u = t.admin.updates;
  const c = t.admin.center;
  const owner = useSession((s) => s.user?.role === 'owner');
  const [adding, setAdding] = useState(false);
  const [remove, setRemove] = useState<TrustedKey | null>(null);
  return (
    <div className="stack">
      <div className="admin__tools">
        <p className="muted">{owner ? u.trustText : u.trustOwner}</p>
        <Button icon={KeyRound} disabled={!owner} onClick={() => setAdding(true)}>
          {u.addKey}
        </Button>
      </div>
      {!keys.length ? (
        <p className="muted empty">{c.noTrusted}</p>
      ) : (
        <Table
          label={u.trust}
          rows={keys}
          rowKey={(k) => k.fingerprint}
          columns={[
            { key: 'name', label: u.publisher, cell: (k) => <b>{k.name}</b> },
            { key: 'print', label: c.fingerprint, cell: (k) => <code>{k.fingerprint}</code> },
          ]}
          actions={(k) => <IconButton label={`${t.app.delete}: ${k.name}`} icon={Trash2} disabled={!owner} onClick={() => setRemove(k)} />}
        />
      )}
      {adding && (
        <AddKey
          onClose={() => setAdding(false)}
          onDone={(k) => {
            setAdding(false);
            toast(u.keyAdded(k.name));
            void onChange();
          }}
        />
      )}
      {remove && (
        <Confirmed
          title={u.removeKey}
          submit={t.app.delete}
          danger
          onClose={() => setRemove(null)}
          run={(password) => distrustKey(remove.fingerprint, password)}
          onDone={() => {
            setRemove(null);
            toast(c.deleted);
            void onChange();
          }}
        >
          <p>{u.removeKeyText(remove.name)}</p>
          <Fingerprint of={remove} />
        </Confirmed>
      )}
    </div>
  );
}

const Fingerprint = ({ of }: { of: TrustedKey }) => {
  const c = useT().admin.center;
  return (
    <div className="stack stack--tight">
      <span className="jm-field__label">
        {c.fingerprint}: {of.name}
      </span>
      <code className="secret">{of.fingerprint}</code>
    </div>
  );
};

function AddKey({ onClose, onDone }: { onClose(): void; onDone(k: TrustedKey): void }) {
  const t = useT();
  const u = t.admin.updates;
  const [key, setKey] = useState('');
  const [name, setName] = useState('');
  const [read, setRead] = useState<TrustedKey | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // First the fingerprint, compared with what the publisher says; only then the password.
  if (read)
    return (
      <Confirmed title={u.addKey} submit={u.trustIt} onClose={onClose} run={(password) => trustKey(key.trim(), read.name, password)} onDone={() => onDone(read)}>
        <Fingerprint of={read} />
        <Note tone="warning">{u.compare}</Note>
      </Confirmed>
    );
  return (
    <Dialog title={u.addKey} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          setBusy(true);
          setError(null);
          try {
            setRead(await readKey(key.trim(), name.trim()));
          } catch (x) {
            setError(x instanceof ApiError && x.status === 400 ? u.notKey : sentence(x));
          }
          setBusy(false);
        }}
      >
        <TextArea label={u.publicKey} hint={u.publicKeyHint} value={key} rows={3} required onChange={setKey} />
        <TextField label={`${u.publisher}, ${t.app.optional}`} hint={u.publisherHint} value={name} maxLength={64} onChange={(e) => setName(e.target.value)} />
        <FormError>{error}</FormError>
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {u.showFingerprint}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** An action that asks for the person's own password. */
function Confirmed({ title, submit, danger, run, onDone, onClose, children }: { title: string; submit: string; danger?: boolean; run(password: string): Promise<unknown>; onDone(): void; onClose(): void; children: ReactNode }) {
  const t = useT();
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog title={title} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          setBusy(true);
          setError(null);
          try {
            await run(password);
            onDone();
          } catch (x) {
            if (x instanceof ApiError && x.code === 'wrong_password') setWrong(t.auth.mismatch);
            else setError(sentence(x));
            setBusy(false);
          }
        }}
      >
        {children}
        <PasswordField
          label={t.auth.current}
          showLabel={t.auth.show}
          hideLabel={t.auth.hide}
          autoComplete="current-password"
          required
          error={wrong}
          value={password}
          onChange={(e) => {
            setPassword(e.target.value);
            setWrong(null);
          }}
        />
        <FormError>{error}</FormError>
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant={danger ? 'danger' : 'primary'} type="submit" loading={busy}>
            {submit}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
