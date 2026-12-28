import type { Language } from '@jafari/maps';
import { Button, Select, toast } from '@jafari/maps-ui';
import gb from 'flag-icons/flags/4x3/gb.svg';
import kz from 'flag-icons/flags/4x3/kz.svg';
import ru from 'flag-icons/flags/4x3/ru.svg';
import { KeyRound, LogIn, LogOut, ShieldCheck, Siren, Smartphone, UserRound } from 'lucide-react';
import { lazy, Suspense, useRef, useState } from 'react';
import { LANGUAGE_NAMES, t as dict, useLang, useT } from '../../i18n';
import { explain } from '../../lib/errors';
import { go, openCentre, useNav } from '../../lib/nav';
import { isAdmin, type User, signOut, useSession } from '../../lib/session';
import { LANGUAGES, settings } from '../../lib/settings';
import { PasswordDialog } from '../auth/PasswordDialog';
import { openAuth } from '../auth/store';

const TotpDialog = lazy(() => import('../auth/TotpDialog').then((m) => ({ default: m.TotpDialog })));
const FLAGS: Record<Language, string> = { kk: kz, ru, en: gb };

/** Language and account, one press away: at the end of the tools, on a phone above the map. */
export function Quick() {
  const t = useT();
  const lang = useLang();
  const { user, setup, status } = useSession((s) => s);
  return (
    <div className="quick">
      <Select<Language>
        bare
        label={t.menu.language}
        value={lang}
        onChange={(language) => settings.set({ language })}
        options={LANGUAGES.map((l) => ({ value: l, label: LANGUAGE_NAMES[l], image: FLAGS[l] }))}
      />
      {user ? (
        <Account user={user} />
      ) : (
        // Until the session is known, someone signed in would be asked to sign in again.
        <button type="button" id="account" className="mode" disabled={status === 'loading'} onClick={openAuth} data-tip={setup ? t.auth.setup : t.menu.signIn}>
          <LogIn size={20} aria-hidden />
          <span>{setup ? t.auth.setup : t.menu.signIn}</span>
        </button>
      )}
    </div>
  );
}

const WIDTH = 264;

function Account({ user }: { user: User }) {
  const t = useT();
  const elsewhere = useNav((n) => n.body !== null);
  const organization = useSession((s) => s.organization);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [password, setPassword] = useState(false);
  const [totp, setTotp] = useState(false);
  const [busy, setBusy] = useState(false);
  const name = user.name || user.login;
  const close = () => menu.current?.hidePopover();
  return (
    <>
      <button ref={button} type="button" id="account" className="mode" popoverTarget="account-menu">
        <UserRound size={20} aria-hidden />
        <span>{name}</span>
      </button>
      <div
        ref={menu}
        id="account-menu"
        className="account"
        popover="auto"
        role="group"
        aria-label={t.menu.account}
        style={{ width: WIDTH }}
        onBeforeToggle={(e) => {
          const r = button.current!.getBoundingClientRect();
          e.currentTarget.style.top = `${r.bottom + 8}px`;
          e.currentTarget.style.left = `${Math.max(12, Math.min(r.right - WIDTH, innerWidth - WIDTH - 12))}px`;
        }}
      >
        <p>
          <b>{name}</b>
          <br />
          <span className="muted">
            {t.auth.roles[user.role]}, {organization}
          </span>
        </p>
        {/* The centre works over the map of the Earth. */}
        {!elsewhere && (
          <Button icon={Siren} block onClick={() => (close(), openCentre())}>
            {t.menu.command}
          </Button>
        )}
        {isAdmin(user) && (
          <Button icon={ShieldCheck} block onClick={() => (close(), go({ admin: 'updates' }))}>
            {t.menu.admin}
          </Button>
        )}
        {/* The directory of the organization keeps the password of its people. */}
        {user.origin !== 'ldap' && (
          <Button icon={KeyRound} block onClick={() => (close(), setPassword(true))}>
            {t.auth.change}
          </Button>
        )}
        <Button icon={Smartphone} block onClick={() => (close(), setTotp(true))}>
          {t.totp.title}
        </Button>
        <Button
          icon={LogOut}
          block
          loading={busy}
          onClick={async () => {
            setBusy(true);
            try {
              await signOut();
              toast(dict().auth.signedOut);
            } catch (e) {
              toast(explain(e).title, { tone: 'error' });
              setBusy(false);
            }
          }}
        >
          {t.menu.signOut}
        </Button>
      </div>
      {password && <PasswordDialog onClose={() => setPassword(false)} />}
      {totp && (
        <Suspense>
          <TotpDialog onClose={() => setTotp(false)} />
        </Suspense>
      )}
    </>
  );
}
