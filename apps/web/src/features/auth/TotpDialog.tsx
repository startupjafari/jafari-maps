import { Button, Dialog, IconButton, Note, PasswordField, TextField, toast } from '@jafari/maps-ui';
import { Copy, Download } from 'lucide-react';
import { type FormEvent, type ReactNode, useMemo, useState } from 'react';
import { encode } from 'uqr';
import { t as dict, useT } from '../../i18n';
import { ApiError } from '../../lib/api';
import { explain } from '../../lib/errors';
import { beginTotp, confirmTotp, disableTotp, useSession } from '../../lib/session';
import { copy, download } from '../../lib/share';
import { cleanCode, CodeField } from './code';

export function TotpDialog({ onClose }: { onClose(): void }) {
  const t = useT();
  // Fixed while the dialog is open: turning the code on must not swap the recovery codes for the other form.
  const [on] = useState(useSession((s) => !!s.user?.totp));
  const [codes, setCodes] = useState<string[] | null>(null);
  // The codes are shown once, so only the button that says they are saved closes them.
  return (
    <Dialog title={codes ? t.totp.codes : t.totp.title} closeLabel={t.app.close} onClose={onClose} locked={!!codes}>
      {codes ? <Recovery
          codes={codes}
          onClose={() => {
            // Not earlier: on a phone it would lie over the button of this window.
            toast(t.totp.enabled);
            onClose();
          }}
        /> : on ? <Disable onClose={onClose} /> : <Enable onCodes={setCodes} onClose={onClose} />}
    </Dialog>
  );
}

/** One form of the dialog: runs, waits, shows what went wrong. */
function Form({ submit, label, onClose, children }: { submit(): Promise<void>; label: string; onClose(): void; children: ReactNode }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  return (
    <form
      className="stack"
      onSubmit={async (e: FormEvent) => {
        e.preventDefault();
        setBusy(true);
        await submit();
        setBusy(false);
      }}
    >
      {children}
      <div className="jm-dialog__foot">
        <Button onClick={onClose}>{t.app.cancel}</Button>
        <Button variant="primary" type="submit" loading={busy}>
          {label}
        </Button>
      </div>
    </form>
  );
}

const codeOf = (e: unknown) => (e instanceof ApiError ? e.code : '');
const words = (e: unknown) => {
  const { title, text } = explain(e);
  return [title, text].filter(Boolean).join('. ');
};

function Enable({ onCodes, onClose }: { onCodes(codes: string[]): void; onClose(): void }) {
  const t = useT();
  const [password, setPassword] = useState('');
  const [key, setKey] = useState<{ secret: string; uri: string } | null>(null);
  const [code, setCode] = useState('');
  const [error, setError] = useState<string>();
  if (!key)
    return (
      <Form
        label={t.totp.next}
        onClose={onClose}
        submit={() =>
          beginTotp(password).then(setKey, (e) => setError(['wrong_password', 'invalid_credentials', 'invalid_password'].includes(codeOf(e)) ? t.auth.mismatch : words(e)))
        }
      >
        <p>{t.totp.off}</p>
        <p className="muted">{t.totp.apps}</p>
        <PasswordField
          label={t.auth.current}
          autoComplete="current-password"
          showLabel={t.auth.show}
          hideLabel={t.auth.hide}
          required
          value={password}
          error={error}
          onChange={(e) => (setPassword(e.target.value), setError(undefined))}
        />
      </Form>
    );
  return (
    <Form
      label={t.totp.finish}
      onClose={onClose}
      submit={() =>
        confirmTotp(cleanCode(code)).then(
          (codes) => {
            onCodes(codes);
          },
          (e) => setError(codeOf(e) === 'totp_invalid' ? t.auth.codeWrong : words(e)),
        )
      }
    >
      <p>{t.totp.scan}</p>
      <Qr text={key.uri} label={t.totp.qr} />
      <div className="jm-field">
        <span className="jm-field__label">{t.totp.manual}</span>
        <div className="copyline">
          <code className="secret">{key.secret.replace(/(.{4})(?=.)/g, '$1 ')}</code>
          <IconButton label={t.app.copy} icon={Copy} onClick={() => void copy(key.secret)} />
        </div>
      </div>
      <CodeField label={t.totp.code} value={code} error={error} onChange={(v) => (setCode(v), setError(undefined))} />
    </Form>
  );
}

function Disable({ onClose }: { onClose(): void }) {
  const t = useT();
  const [password, setPassword] = useState('');
  const [code, setCode] = useState('');
  const [errors, setErrors] = useState<{ password?: string; code?: string }>({});
  return (
    <Form
      label={t.totp.disable}
      onClose={onClose}
      submit={() =>
        disableTotp(password, cleanCode(code)).then(
          () => {
            toast(dict().totp.disabled);
            onClose();
          },
          (e) =>
            setErrors(
              ['wrong_password', 'invalid_credentials', 'invalid_password'].includes(codeOf(e))
                ? { password: t.auth.mismatch }
                : { code: codeOf(e) === 'totp_invalid' ? t.auth.codeWrong : words(e) },
            ),
        )
      }
    >
      <p>{t.totp.on}</p>
      <PasswordField
        label={t.auth.current}
        autoComplete="current-password"
        showLabel={t.auth.show}
        hideLabel={t.auth.hide}
        required
        autoFocus
        value={password}
        error={errors.password}
        onChange={(e) => (setPassword(e.target.value), setErrors({}))}
      />
      <TextField
        label={t.auth.code}
        hint={t.auth.codeHint}
        value={code}
        error={errors.code}
        required
        maxLength={40}
        autoComplete="one-time-code"
        spellCheck={false}
        onChange={(e) => (setCode(e.target.value), setErrors({}))}
      />
      <p className="muted small">{t.totp.lost}</p>
    </Form>
  );
}

function Recovery({ codes, onClose }: { codes: string[]; onClose(): void }) {
  const t = useT();
  const login = useSession((s) => s.user?.login ?? '');
  const text = codes.join('\n');
  return (
    <>
      <Note tone="warning">{t.totp.codesText}</Note>
      <ul className="secret codes" aria-label={t.totp.codes}>
        {codes.map((c) => (
          <li key={c}>
            <code>{c}</code>
          </li>
        ))}
      </ul>
      <div className="tiles">
        <Button icon={Copy} onClick={() => void copy(text)}>
          {t.app.copy}
        </Button>
        <Button icon={Download} onClick={() => download('jafari-maps-recovery-codes.txt', `${t.totp.file(login)}\n\n${text}\n`, 'text/plain')}>
          {t.totp.download}
        </Button>
      </div>
      <Button variant="primary" block onClick={onClose}>
        {t.totp.done}
      </Button>
    </>
  );
}

/** Drawn here: the secret must not travel to anyone who draws pictures. Dark on light
 *  in both themes, since many applications cannot read the reverse. */
function Qr({ text, label }: { text: string; label: string }) {
  const { d, size } = useMemo(() => {
    const qr = encode(text, { ecc: 'M', border: 4 });
    return { size: qr.size, d: qr.data.flatMap((row, y) => row.flatMap((on, x) => (on ? [`M${x} ${y}h1v1h-1z`] : []))).join('') };
  }, [text]);
  return (
    <svg className="qr" viewBox={`0 0 ${size} ${size}`} role="img" aria-label={label} shapeRendering="crispEdges">
      <path fill="#fff" d={`M0 0h${size}v${size}H0z`} />
      <path fill="#000" d={d} />
    </svg>
  );
}
