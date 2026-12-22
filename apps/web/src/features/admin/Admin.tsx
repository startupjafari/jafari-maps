import { Button, State } from '@jafari/maps-ui';
import { ArrowLeft, Database, KeyRound, LogIn, ScrollText, ShieldAlert, Users } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useT } from '../../i18n';
import { type AdminTab, go } from '../../lib/nav';
import { isAdmin, useSession } from '../../lib/session';
import { openAuth } from '../auth/store';
import { AuditTab } from './AuditTab';
import { DataTab } from './DataTab';
import { KeysTab } from './KeysTab';
import { UsersTab } from './UsersTab';
import './admin.css';

const TABS = [
  { id: 'data', icon: Database, body: DataTab },
  { id: 'users', icon: Users, body: UsersTab },
  { id: 'keys', icon: KeyRound, body: KeysTab },
  { id: 'audit', icon: ScrollText, body: AuditTab },
] as const satisfies readonly { id: AdminTab; icon: unknown; body: unknown }[];

export default function Admin({ tab }: { tab: AdminTab }) {
  const t = useT();
  const user = useSession((s) => s.user);
  const heading = useRef<HTMLHeadingElement>(null);
  const Body = TABS.find((x) => x.id === tab)!.body;
  const nav = useRef<HTMLElement>(null);
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
    // On a phone the strip of tabs is wider than the screen.
    nav.current?.querySelector('[aria-current]')?.scrollIntoView({ inline: 'center', block: 'nearest' });
  }, [tab]);
  return (
    <div className="admin">
      <header className="admin__bar">
        <Button variant="ghost" icon={ArrowLeft} onClick={() => go({ admin: null })}>
          {t.admin.toMap}
        </Button>
        <nav ref={nav} aria-label={t.admin.title}>
          {TABS.map(({ id, icon: Icon }) => (
            <button key={id} type="button" className="admin__tab" aria-current={id === tab ? 'page' : undefined} onClick={() => go({ admin: id })}>
              <Icon size={18} aria-hidden />
              {t.admin.tabs[id]}
            </button>
          ))}
        </nav>
      </header>
      <main className="admin__main">
        <h1 ref={heading} tabIndex={-1}>
          {t.admin.tabs[tab]}
        </h1>
        {isAdmin(user) ? (
          <Body />
        ) : (
          <State
            icon={ShieldAlert}
            title={t.admin.denied}
            text={t.admin.deniedText}
            action={
              !user && (
                <Button icon={LogIn} variant="primary" onClick={openAuth}>
                  {t.menu.signIn}
                </Button>
              )
            }
          />
        )}
      </main>
    </div>
  );
}
