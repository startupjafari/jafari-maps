import { Button, Mark, Note, State } from '@jafari/maps-ui';
import { Earth, PackageOpen } from 'lucide-react';
import { go, toBody } from '../../lib/nav';
import { isAdmin, useSession } from '../../lib/session';
import { useWords } from './body';
import './planet.css';

/** Not an empty ball: what is missing and how it comes here. */
export default function NotInstalled({ body }: { body: string }) {
  const c = useWords();
  const user = useSession((s) => s.user);
  const offline = useSession((s) => s.mode === 'air-gapped');
  return (
    <main className="center">
      <div className="center__card">
        <span className="center__mark">
          <Mark size={32} />
        </span>
      <State icon={PackageOpen} title={c.missing(c.bodies[body]?.name ?? body)} text={c.missingText} />
      <ol className="install">
        <li>{offline ? c.install.carry : c.install.get}</li>
        <li>{c.install.put}</li>
        <li>{c.install.on}</li>
      </ol>
      <p className="muted small">
        {c.install.build} <code>jmaps {body} fetch --tier small</code>, <code>jmaps {body} build</code>
      </p>
      {isAdmin(user) ? (
        <Button block variant="primary" icon={PackageOpen} onClick={() => go({ admin: 'updates' })}>
          {c.install.open}
        </Button>
      ) : (
        <Note>{c.install.ask}</Note>
      )}
      <Button block icon={Earth} onClick={() => toBody(null)}>
          {c.toEarth}
        </Button>
      </div>
    </main>
  );
}
