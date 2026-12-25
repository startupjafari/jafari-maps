import { Button } from '@jafari/maps-ui';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import type { HistoryEntry } from '../../../lib/datacenter';
import { useFormat } from '../../../lib/format';
import { Table } from '../Table';
import { isPictureFile, pictureProblem, problem } from './parts';

const SHOWN = 8;

export function History({ list, name }: { list: readonly HistoryEntry[]; name(id: string): string }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const u = t.admin.updates;
  const a = t.admin.audit;
  const [all, setAll] = useState(false);
  if (!list.length) return <p className="muted empty">{u.noHistory}</p>;
  return (
    <>
      <Table
        label={u.history}
        rows={all ? list : list.slice(0, SHOWN)}
        rowKey={(h) => String(h.id)}
        columns={[
          { key: 'when', label: a.when, num: true, cell: (h) => <span className="line">{f.date(h.time, true)}</span> },
          {
            key: 'what',
            label: a.what,
            cell: (h) => (
              <>
                {(u.actions as Record<string, string>)[h.action] ?? h.action}{' '}
                {h.older && <span className="tag tag--warning">{u.olderShort}</span>}
                {!h.ok && <span className="line danger">{isPictureFile(h.package) ? pictureProblem(t, lang, h.error) : problem(t, h.error)}</span>}
              </>
            ),
          },
          {
            key: 'target',
            label: u.what,
            cell: (h) => (
              <>
                <b className="line">{name(h.target)}</b>
                {h.package && h.package !== h.target && <code>{h.package}</code>}
              </>
            ),
          },
          { key: 'version', label: t.admin.center.version, num: true, cell: (h) => (h.previous !== null && h.previous !== h.version ? u.fromTo(String(h.previous), String(h.version ?? '—')) : String(h.version ?? '—')) },
          { key: 'who', label: a.who, cell: (h) => h.actor ?? a.actors.system },
        ]}
      />
      {!all && list.length > SHOWN && <Button onClick={() => setAll(true)}>{t.app.more}</Button>}
    </>
  );
}
