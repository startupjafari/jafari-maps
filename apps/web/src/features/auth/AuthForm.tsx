import { Button, Dialog, PasswordField, TextField, toast } from '@jafari/maps-ui';
import { useState } from 'react';
import { t as dict, useT } from '../../i18n';
import { ApiError } from '../../lib/api';
import { explain } from '../../lib/errors';
import { createOwner, session, signIn, useSession } from '../../lib/session';
import { closeAuth } from './store';

export function AuthDialog() {
  const t = useT();
  const setup = useSession((s) => s.setup);
  return (
    <Dialog title={setup ? t.auth.setup : t.auth.signIn} closeLabel={t.app.close} onClose={closeAuth}>
      <AuthForm onDone={closeAuth} />
    </Dialog>
  );
}

const LOGIN = /^[a-z0-9._@+-]{2,64}$/i;

export function AuthForm({ onDone }: { onDone?(): void }) {
  const t = useT();
  const setup = useSession((s) => s.setup);
  const [f, setF] = useState({ login: '', password: '', name: '', organization: '', token: '' });
  const [busy, setBusy] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<keyof typeof f | 'form', string>>>({});
  const field = (k: keyof typeof f) => ({
    value: f[k],
    error: errors[k],
    required: true,
    onChange: (e: { target: { value: string } }) => {
      setF({ ...f, [k]: e.target.value });
      setErrors({});
    },
  });
  const submit = async () => {
    if (setup) {
      if (!LOGIN.test(f.login)) return setErrors({ login: t.auth.loginHint });
      if ([...f.password].length < 12) return setErrors({ password: t.auth.passwordHint });
    }
    setBusy(true);
    try {
      if (setup) await createOwner({ ...f, token: f.token.trim(), login: f.login.trim() });
      else await signIn(f.login.trim(), f.password);
      const user = session.get().user;
      if (user) toast(dict().auth.welcome(user.name || user.login));
      onDone?.();
    } catch (e) {
      setBusy(false);
      const code = e instanceof ApiError ? e.code : '';
      if (code === 'invalid_credentials') setErrors({ password: t.auth.wrong });
      else if (code === 'invalid_setup_token') setErrors({ token: t.auth.badToken });
      else if (code === 'invalid_password') setErrors({ password: t.auth.weak });
      else if (code === 'already_configured') session.set({ setup: false });
      else {
        const x = explain(e);
        setErrors({ form: [x.title, x.text].filter(Boolean).join('. ') });
      }
    }
  };
  return (
    <form
      className="stack"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      {setup && (
        <>
          <p className="muted">{t.auth.setupText}</p>
          <TextField label={t.auth.setupToken} hint={t.auth.setupTokenHint} autoComplete="off" {...field('token')} />
          <TextField label={t.auth.organization} autoComplete="organization" maxLength={100} {...field('organization')} />
          <TextField label={t.auth.name} autoComplete="name" maxLength={100} {...field('name')} />
        </>
      )}
      <TextField label={t.auth.login} hint={setup ? t.auth.loginHint : undefined} autoComplete="username" autoCapitalize="none" spellCheck={false} {...field('login')} />
      <PasswordField
        label={t.auth.password}
        hint={setup ? t.auth.passwordHint : undefined}
        showLabel={t.auth.show}
        hideLabel={t.auth.hide}
        autoComplete={setup ? 'new-password' : 'current-password'}
        {...field('password')}
      />
      {errors.form && (
        <p className="jm-field__error" role="alert">
          {errors.form}
        </p>
      )}
      <Button variant="primary" type="submit" block loading={busy}>
        {setup ? t.auth.create : t.auth.submit}
      </Button>
    </form>
  );
}
