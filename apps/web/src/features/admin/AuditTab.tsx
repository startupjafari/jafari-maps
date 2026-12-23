import { Button, Note, State, toast } from '@jafari/maps-ui';
import { ScrollText } from 'lucide-react';
import { useState } from 'react';
import { useT } from '../../i18n';
import { api } from '../../lib/api';
import { auditDetails, auditTarget } from '../../lib/auditDetails';
import { useLoad } from '../../lib/data';
import { explain, problem } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { Failure } from '../search/SearchSheet';
import { Table, TableSkeleton } from './Table';

interface Entry {
  id: number;
  time: string;
  action: string;
  actor: { type: 'user' | 'key' | 'system' | 'anonymous'; id: string | null; name: string | null };
  target: string | null;
  ip: string | null;
  details: Record<string, unknown>;
}
const LIMIT = 50;
const page = (before?: number, signal?: AbortSignal) => api<Entry[]>(`/audit?limit=${LIMIT}${before ? `&before=${before}` : ''}`, { signal });

export function AuditTab() {
  const t = useT();
  const f = useFormat();
  const a = t.admin.audit;
  const { data, error, reload } = useLoad('audit', (signal) => page(undefined, signal));
  const [older, setOlder] = useState<Entry[]>([]);
  const [end, setEnd] = useState(false);
  const [busy, setBusy] = useState(false);
  if (error) return <Failure error={error} retry={reload} />;
  if (!data) return <TableSkeleton />;
  const rows = [...data, ...older];
  if (!rows.length) return <State icon={ScrollText} title={a.empty} />;
  const details = (d: Record<string, unknown>) => auditDetails(d, { words: a, roles: t.auth.roles, bytes: f.bytes, date: f.date, problem });
  return (
    <>
      <Note>{a.privacy}</Note>
      <Table
        label={t.admin.tabs.audit}
        rows={rows}
        rowKey={(r) => String(r.id)}
        columns={[
          { key: 'when', label: a.when, num: true, cell: (r) => <span className="when">{f.date(r.time, true)}</span> },
          { key: 'who', label: a.who, cell: (r) => r.actor.name ?? a.actors[r.actor.type] },
          { key: 'what', label: a.what, cell: (r) => (a.actions as Record<string, string>)[r.action] ?? <code>{r.action}</code> },
          { key: 'details', label: a.details, cell: (r) => <span className="muted wrap">{[auditTarget(r.target), details(r.details)].filter(Boolean).join('; ') || '—'}</span> },
          { key: 'ip', label: a.ip, num: true, cell: (r) => r.ip ?? '—' },
        ]}
      />
      {rows.length % LIMIT === 0 && !end && (
        <Button
          loading={busy}
          onClick={async () => {
            setBusy(true);
            try {
              const next = await page(rows.at(-1)!.id);
              setOlder([...older, ...next]);
              if (next.length < LIMIT) setEnd(true);
            } catch (e) {
              toast(explain(e).title, { tone: 'error' });
            }
            setBusy(false);
          }}
        >
          {t.app.more}
        </Button>
      )}
    </>
  );
}
