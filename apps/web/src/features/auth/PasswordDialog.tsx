import { Button, Dialog, PasswordField, toast } from '@jafari/maps-ui';
import { useState } from 'react';
import { useT } from '../../i18n';
import { ApiError } from '../../lib/api';
import { explain } from '../../lib/errors';
import { changePassword, session } from '../../lib/session';

export function PasswordDialog({ onClose }: { onClose(): void }) {
  const t = useT();
  const [f, setF] = useState({ current: '', next: '' });
  const [busy, setBusy] = useState(false);
  const [errors, setErrors] = useState<{ current?: string; next?: string }>({});
  const field = (k: keyof typeof f) => ({
    value: f[k],
    error: errors[k],
    required: true,
    showLabel: t.auth.show,
    hideLabel: t.auth.hide,
    onChange: (e: { target: { value: string } }) => {
      setF({ ...f, [k]: e.target.value });
      setErrors({});
    },
  });
  const submit = async () => {
    // The server has one code for a wrong current and a weak new password, so its
    // rules for the new one are checked here first.
    const n = [...f.next].length;
    if (n < 12) return setErrors({ next: t.auth.passwordHint });
    if (n > 256 || f.next.trim().toLowerCase() === session.get().user?.login.toLowerCase()) return setErrors({ next: t.auth.weak });
    setBusy(true);
    try {
      await changePassword(f.current, f.next);
      toast(t.auth.changed);
      onClose();
    } catch (e) {
      setBusy(false);
      const code = e instanceof ApiError ? e.code : '';
      if (code === 'wrong_password') setErrors({ current: t.auth.mismatch });
      else setErrors({ next: explain(e).title });
    }
  };
  return (
    <Dialog title={t.auth.change} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <PasswordField label={t.auth.current} autoComplete="current-password" {...field('current')} />
        <PasswordField label={t.auth.next} hint={`${t.auth.passwordHint}. ${t.auth.changeText}`} autoComplete="new-password" {...field('next')} />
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
