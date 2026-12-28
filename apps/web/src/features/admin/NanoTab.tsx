import { Button, Select, Switch, toast } from '@jafari/maps-ui';
import { Trash2 } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { deskDict } from '../../i18n/nano-desk';
import { date } from '../../i18n/plural';
import { api } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { loadDesk, SKILLS, type Skill } from '../nano/self-desk';
import { Failure } from '../search/SearchSheet';
import { Table, TableSkeleton } from './Table';

const WHO = ['everybody', 'viewer', 'editor', 'admin'] as const;
type Who = (typeof WHO)[number];
interface Rules {
  journal: boolean;
  keep_days: number;
  skills: Partial<Record<Skill, Who>>;
  /** Channels of Telegram in whose chats it answers. */
  telegram: string[];
}
interface Channel {
  id: string;
  name: string;
  enabled: boolean;
  to: { kind: string };
}
interface Note {
  id: number;
  day: string;
  kind: string;
  good: boolean | null;
  text: string;
}
interface Journal {
  counts: { kind: string; good: number; bad: number; unread: number }[];
  notes: Note[];
  next: number | null;
}

/** What the organization decides about Jafari Nano: who may ask about what, and whether requests are kept to make it better. */
export function NanoTab() {
  const lang = useLang();
  const d = deskDict[lang];
  const { data, error, reload } = useLoad('nano-rules', (signal) => api<Rules>('/assistant/rules', { signal }), { keep: true });
  const journal = useLoad('nano-journal', (signal) => api<Journal>('/assistant/journal', { signal }), { keep: true });
  // A server without channels has no Telegram either.
  const channels = useLoad('nano-channels', (signal) => api<Channel[]>('/channels', { signal }).then((l) => l.filter((c) => c.to.kind === 'telegram')), { keep: true });
  const [older, setOlder] = useState<Journal | null>(null);
  const [busy, setBusy] = useState(false);
  if (error) return <Failure error={error} retry={reload} />;
  if (!data) return <TableSkeleton />;
  const save = async (change: Partial<Rules>) => {
    const { journal: on, skills, telegram } = { ...data, ...change };
    setBusy(true);
    try {
      await api('/assistant/rules', { method: 'PUT', body: { journal: on, skills, telegram } });
      toast(d.saved);
      reload();
      setOlder(null);
      journal.reload();
      void loadDesk();
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    }
    setBusy(false);
  };
  const more = async (before: number) => {
    const next = await api<Journal>(`/assistant/journal?before=${before}`).catch(() => null);
    if (next) setOlder((x) => ({ ...next, notes: [...(x?.notes ?? []), ...next.notes] }));
  };
  const clear = async () => {
    await api('/assistant/journal', { method: 'DELETE' });
    toast(d.cleared);
    setOlder(null);
    journal.reload();
  };
  const notes = [...(journal.data?.notes ?? []), ...(older?.notes ?? [])];
  const next = older ? older.next : journal.data?.next;
  return (
    <div className="nano-desk">
      <section aria-label={d.rules}>
        <h3>{d.rules}</h3>
        <p>{d.rulesText}</p>
        <div className="nano-desk__rules">
          {SKILLS.map((s) => (
            <Select
              key={s}
              label={d.skill[s]}
              value={data.skills[s] ?? 'everybody'}
              disabled={busy}
              options={WHO.map((w) => ({ value: w, label: d.who[w] }))}
              onChange={(w) => void save({ skills: { ...data.skills, [s]: w } })}
            />
          ))}
        </div>
      </section>
      <section aria-label="Telegram">
        <h3>Telegram</h3>
        <p>{d.telegramText}</p>
        {channels.data?.map((c) => (
          <Switch
            key={c.id}
            label={d.telegramOn(c.name)}
            hint={c.enabled ? undefined : d.telegramOff}
            checked={data.telegram.includes(c.id)}
            disabled={busy}
            onChange={(on) => void save({ telegram: on ? [...data.telegram, c.id] : data.telegram.filter((x) => x !== c.id) })}
          />
        ))}
        {!channels.data?.length && <p>{d.telegramNone}</p>}
      </section>
      <section aria-label={d.journal}>
        <h3>{d.journal}</h3>
        <Switch label={d.journalOn} hint={d.journalText(data.keep_days)} checked={data.journal} disabled={busy} onChange={(on) => void save({ journal: on })} />
        <h4>{d.counts}</h4>
        {!journal.data?.counts.length ? (
          <p>{d.noCounts}</p>
        ) : (
          <ul>
            {journal.data.counts.map((c) => (
              <li key={c.kind}>{c.kind === 'unread' ? `${d.kind.unread}: ${c.unread}` : `${d.kind[c.kind] ?? c.kind}: ${d.good} ${c.good}, ${d.bad} ${c.bad}`}</li>
            ))}
          </ul>
        )}
        <h4>{d.notes}</h4>
        {!notes.length ? (
          <p>{d.noNotes}</p>
        ) : (
          <>
            <Table
              label={d.notes}
              rows={notes}
              rowKey={(n) => String(n.id)}
              columns={[
                { key: 'text', label: d.text, cell: (n) => n.text },
                { key: 'mark', label: d.mark, cell: (n) => (n.good === null ? d.unread : n.good ? d.good : d.bad) },
                { key: 'day', label: d.day, num: true, cell: (n) => date(lang, Date.parse(n.day)) },
              ]}
            />
            <div className="nano-desk__do">
              {next && <Button onClick={() => void more(next)}>{d.more}</Button>}
              <Button variant="danger" icon={Trash2} onClick={() => void clear()}>
                {d.clear}
              </Button>
            </div>
          </>
        )}
      </section>
    </div>
  );
}
