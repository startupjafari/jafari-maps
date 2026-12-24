import { Button, Dialog, PasswordField } from '@jafari/maps-ui';
import { useState } from 'react';
import { useT } from '../../../i18n';
import { FormError, sentence } from './parts';

interface Props {
  title: string;
  label: string;
  hint: string;
  onSave(secret: string): Promise<unknown>;
  onClose(): void;
  onSaved(): void;
}

/** Asks for a key or a token that the server keeps and never shows. */
export function KeyDialog({ title, label, hint, onSave, onClose, onSaved }: Props) {
  const t = useT();
  const d = t.admin.sources;
  const [key, setKey] = useState('');
  const [busy, setBusy] = useState(false);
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
            await onSave(key.trim());
            onSaved();
          } catch (x) {
            setError(sentence(x));
            setBusy(false);
          }
        }}
      >
        <PasswordField
          label={label}
          hint={hint}
          showLabel={d.keyShow}
          hideLabel={d.keyHide}
          autoComplete="off"
          spellCheck={false}
          required
          maxLength={4096}
          value={key}
          onChange={(e) => setKey(e.target.value)}
        />
        <FormError>{error}</FormError>
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy} disabled={!key.trim()}>
            {t.app.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
