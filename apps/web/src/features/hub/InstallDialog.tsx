import { Button, Dialog, Note } from '@jafari/maps-ui';
import { useState } from 'react';
import { useLang, useT } from '../../i18n';
import { hubDict } from '../../i18n/hub';
import { useFormat } from '../../lib/format';
import { type Hub, type HubItem, isSource, type Total } from '../../lib/hub';
import { fullTitle } from './parts';

interface Props {
  items: readonly HubItem[];
  total: Total;
  disk: Hub['disk'];
  onInstall(): Promise<void>;
  onClose(): void;
}

/** The last look before the start: what, how much, and what changes for everyone. */
export function InstallDialog({ items, total, disk, onInstall, onClose }: Props) {
  const t = useT();
  const lang = useLang();
  const c = hubDict[lang];
  const f = useFormat();
  const [busy, setBusy] = useState(false);
  const short = total.need > 0 && total.need + disk.reserve > disk.free;
  const has = (id: string) => items.some((i) => i.id === id);
  // Its map is not on the list, but comes with it.
  const heights = items.some((i) => i.kind === 'terrain' && !has(i.id.replace('terrain:', 'map:')));
  return (
    <Dialog title={c.askTitle} closeLabel={t.app.close} onClose={onClose}>
      <ul className="plain hub__order">
        {items.map((i) => (
          <li key={i.id}>
            <span>{fullTitle(c, i, lang)}</span>
            <span className="muted jm-num">{i.kind === 'terrain' && has(i.id.replace('terrain:', 'map:')) ? c.withMap : isSource(i) || i.bytes === null ? c.unknownSize : f.bytes(i.bytes)}</span>
          </li>
        ))}
      </ul>
      {total.need > 0 && (
        <dl className="pairs">
          <div>
            <dt>{c.askLoad}</dt>
            <dd className="jm-num">{f.bytes(total.download)}</dd>
          </div>
          <div>
            <dt>{c.askNeed}</dt>
            <dd>
              <span className="jm-num">{f.bytes(total.need)}</span>
              <span className="line muted wrap">{c.askNeedNote}</span>
            </dd>
          </div>
          <div>
            <dt>{c.askLeft}</dt>
            <dd className="jm-num">{f.bytes(Math.max(0, disk.free - total.need))}</dd>
          </div>
        </dl>
      )}
      {short && <Note tone="warning">{c.noRoom(f.bytes(total.need + disk.reserve), f.bytes(disk.free))}</Note>}
      {items.some((i) => i.kind !== 'layer') && <Note>{`${heights ? `${c.askTerrain} ` : ''}${c.askMap}`}</Note>}
      {items.some(isSource) && <Note>{c.askSource}</Note>}
      <div className="jm-dialog__foot">
        <Button onClick={onClose}>{t.app.cancel}</Button>
        <Button
          variant="primary"
          loading={busy}
          disabled={short}
          onClick={async () => {
            setBusy(true);
            await onInstall();
            setBusy(false);
          }}
        >
          {items.every((i) => i.state !== 'available') ? c.update : c.install}
        </Button>
      </div>
    </Dialog>
  );
}
