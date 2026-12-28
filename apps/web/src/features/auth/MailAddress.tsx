import { Button, TextField, toast } from '@jafari/maps-ui';
import { useEffect, useState } from 'react';
import { useLang } from '../../i18n';
import { riskDict } from '../../i18n/nano-risk';
import { api } from '../../lib/api';
import { explain } from '../../lib/errors';

interface Mail {
  /** The administrator has a mail channel that serves people. */
  ready: boolean;
  address: string | null;
}
/** Where personal mail goes. Only its owner sees the address. */
export default function MailAddress() {
  const w = riskDict[useLang()].channels;
  const [mail, setMail] = useState<Mail | null>(null);
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const ctl = new AbortController();
    api<Mail>('/auth/mail', { signal: ctl.signal }).then((m) => (setMail(m), setText(m.address ?? '')), () => {});
    return () => ctl.abort();
  }, []);
  if (!mail) return null;
  if (!mail.ready && !mail.address) return <p className="muted small">{w.mailOff}</p>;
  const save = async (address: string | null) => {
    setBusy(true);
    try {
      const m = await api<Mail>('/auth/mail', { method: 'PUT', body: { address } });
      setMail(m);
      setText(m.address ?? '');
      toast(address ? w.saved : w.forgotten);
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    } finally {
      setBusy(false);
    }
  };
  return (
    <form className="stack" onSubmit={(e) => (e.preventDefault(), void save(text.trim() || null))}>
      <TextField label={w.mail} hint={w.mailHint} type="email" autoComplete="email" value={text} onChange={(e) => setText(e.target.value)} />
      <Button type="submit" loading={busy}>
        {text.trim() || !mail.address ? w.save : w.forget}
      </Button>
    </form>
  );
}
