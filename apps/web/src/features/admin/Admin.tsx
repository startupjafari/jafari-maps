import { Button, Dialog, State } from '@jafari/maps-ui';
import { KeyRound, LibraryBig, LogIn, PackageCheck, Radio, ScrollText, Send, ShieldAlert, Sparkles, Users } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useLang, useT } from '../../i18n';
import { channelsDict } from '../../i18n/channels';
import { hubDict } from '../../i18n/hub';
import { deskDict } from '../../i18n/nano-desk';
import { type AdminTab, go, nav } from '../../lib/nav';
import { isAdmin, useSession } from '../../lib/session';
import { openAuth } from '../auth/store';
import { HubTab } from '../hub/HubTab';
import { AuditTab } from './AuditTab';
import { DataTab } from './DataTab';
import { ChannelsTab } from './ChannelsTab';
import { KeysTab } from './KeysTab';
import { NanoTab } from './NanoTab';
import { SourcesTab } from './sources/SourcesTab';
import { UsersTab } from './UsersTab';
import './admin.css';

const TABS = [
  { id: 'updates', icon: PackageCheck, body: DataTab },
  { id: 'sources', icon: Radio, body: SourcesTab },
  { id: 'hub', icon: LibraryBig, body: HubTab },
  { id: 'users', icon: Users, body: UsersTab },
  { id: 'keys', icon: KeyRound, body: KeysTab },
  { id: 'channels', icon: Send, body: ChannelsTab },
  { id: 'nano', icon: Sparkles, body: NanoTab },
  { id: 'audit', icon: ScrollText, body: AuditTab },
] as const satisfies readonly { id: AdminTab; icon: unknown; body: unknown }[];

/** A window over the map: the map stays where it was. */
export default function Admin({ tab }: { tab: AdminTab }) {
  const t = useT();
  const user = useSession((s) => s.user);
  const lang = useLang();
  const names = { ...t.admin.tabs, hub: hubDict[lang].tab, channels: channelsDict[lang].tab, nano: deskDict[lang].tab };
  const { id: open, body: Body } = TABS.find((x) => x.id === tab)!;
  const strip = useRef<HTMLElement>(null);
  useEffect(() => {
    // On a phone the strip of tabs is wider than the screen; a new tab starts from its top.
    strip.current?.querySelector('[aria-current]')?.scrollIntoView({ inline: 'center', block: 'nearest' });
    strip.current?.nextElementSibling?.scrollTo(0, 0);
  }, [tab]);
  useEffect(
    () => () =>
      queueMicrotask(() => {
        // The menu item that opened the window is hidden by now: focus goes to the button of that menu.
        if (!nav.get().admin && document.activeElement === document.body) document.getElementById('account')?.focus();
      }),
    [],
  );
  return (
    <Dialog
      title={t.admin.title}
      closeLabel={t.app.close}
      onClose={() => go({ admin: null, source: null })}
      wide
      bar={
        <nav ref={strip} className="admin__tabs" aria-label={t.admin.title}>
          {TABS.filter((x) => x.id !== 'hub' || isAdmin(user)).map(({ id, icon: Icon }) => (
            <button key={id} type="button" className="admin__tab" aria-current={id === tab ? 'page' : undefined} onClick={() => go({ admin: id, source: null })}>
              <Icon size={18} aria-hidden />
              {names[id]}
            </button>
          ))}
        </nav>
      }
    >
      <section className="admin" aria-label={names[open]}>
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
      </section>
    </Dialog>
  );
}
