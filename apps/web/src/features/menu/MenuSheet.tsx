import type { Language } from '@jafari/maps';
import { Button, Segmented, Switch, toast } from '@jafari/maps-ui';
import { KeyRound, LogIn, LogOut, ShieldCheck } from 'lucide-react';
import { useState } from 'react';
import { LANGUAGE_NAMES, t as dict, useLang, useT } from '../../i18n';
import { useDataset } from '../../lib/data';
import { explain } from '../../lib/errors';
import { usePhone } from '../../lib/media';
import { go } from '../../lib/nav';
import { isAdmin, signOut, useSession } from '../../lib/session';
import { LANGUAGES, settings, useSettings } from '../../lib/settings';
import { PasswordDialog } from '../auth/PasswordDialog';
import { openAuth } from '../auth/store';
import { DatasetFacts } from '../DatasetFacts';
import { Sheet } from '../Sheet';

export default function MenuSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const phone = usePhone();
  const { user, organization, setup, serverVersion } = useSession((s) => s);
  const recent = useSettings((s) => s.recent);
  const dataset = useDataset();
  const [busy, setBusy] = useState(false);
  const [password, setPassword] = useState(false);
  return (
    <Sheet id="menu" title={t.menu.title} onClose={onClose}>
      <div className="section">
        <h3>{t.menu.account}</h3>
        {user ? (
          <>
            <p>
              <b>{user.name || user.login}</b>
              <br />
              <span className="muted">
                {t.auth.roles[user.role]}, {organization}
              </span>
            </p>
            <div className="actions">
              {isAdmin(user) && (
                <Button icon={ShieldCheck} onClick={() => go({ admin: 'data' })}>
                  {t.menu.admin}
                </Button>
              )}
              <Button icon={KeyRound} onClick={() => setPassword(true)}>
                {t.auth.change}
              </Button>
              <Button
                icon={LogOut}
                loading={busy}
                onClick={async () => {
                  setBusy(true);
                  try {
                    await signOut();
                    toast(dict().auth.signedOut);
                  } catch (e) {
                    toast(explain(e).title, { tone: 'error' });
                  }
                  setBusy(false);
                }}
              >
                {t.menu.signOut}
              </Button>
            </div>
            {password && <PasswordDialog onClose={() => setPassword(false)} />}
          </>
        ) : (
          <>
            <p className="muted">{t.menu.signedOut}</p>
            <Button icon={LogIn} variant="primary" onClick={openAuth}>
              {setup ? t.auth.setup : t.menu.signIn}
            </Button>
          </>
        )}
      </div>
      <div className="section">
        <h3>{t.menu.language}</h3>
        <Segmented<Language>
          label={t.menu.language}
          value={lang}
          onChange={(language) => settings.set({ language })}
          options={LANGUAGES.map((l) => ({ value: l, label: LANGUAGE_NAMES[l] }))}
        />
        <Switch label={t.menu.recent} hint={t.menu.recentHint} checked={recent} onChange={(on) => settings.set({ recent: on })} />
      </div>
      {dataset && (
        <div className="section">
          <h3>{t.data.title}</h3>
          <DatasetFacts dataset={dataset} />
        </div>
      )}
      <div className="section">
        <h3>{t.here.title}</h3>
        <p className="muted">{t.here.hint}</p>
      </div>
      {!phone && (
        <div className="section">
          <h3>{t.menu.keyboard}</h3>
          <dl className="keys">
            <dt>
              <kbd>/</kbd>
            </dt>
            <dd>{t.menu.keys.search}</dd>
            <dt>
              <kbd>Esc</kbd>
            </dt>
            <dd>{t.menu.keys.close}</dd>
            <dt>
              <kbd>←</kbd> <kbd>↑</kbd> <kbd>→</kbd> <kbd>↓</kbd>
            </dt>
            <dd>{t.menu.keys.move}</dd>
            <dt>
              <kbd>+</kbd> <kbd>−</kbd>
            </dt>
            <dd>{t.menu.keys.zoom}</dd>
          </dl>
        </div>
      )}
      {serverVersion && <p className="section muted small">Jafari Maps. {t.menu.version(serverVersion)}</p>}
    </Sheet>
  );
}
