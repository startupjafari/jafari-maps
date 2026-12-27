import { Button, Select, State, toast } from '@jafari/maps-ui';
import { PenLine, ScrollText, Siren, Square } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { channelsDict } from '../../i18n/channels';
import { riskDict } from '../../i18n/nano-risk';
import { dayTime } from '../../i18n/plural';
import { explain } from '../../lib/errors';
import { canEditLayers, useSession } from '../../lib/session';
import { mapState } from '../../map/controller';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { entryText } from './drill-text';
import { endDrill, getJournal, loadDrills, startDrill, useDrills, writeDown } from './duty';
import type { Kind } from './model';
import { Trouble } from './parts';
import { usePoll } from './store';

const SCENES = ['earthquake', 'fire', 'flood', 'storm', 'infrastructure'] as const satisfies readonly Kind[];

const REAL = 'real';

/** What was accepted, done and tried out, the last first. Nothing in it can be changed. */
export function Journal() {
  const lang = useLang();
  const d = riskDict[lang];
  const w = channelsDict[lang];
  const editor = useSession((s) => canEditLayers(s.user));
  const poll = usePoll('journal', async (s) => (await loadDrills(s), getJournal(100, s)));
  const running = useDrills();
  const [text, setText] = useState('');
  const [of, setOf] = useState('');
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<{ kind: (typeof SCENES)[number]; km: string } | null>(null);
  // A drill that is over is not chosen any more.
  const about = of === REAL || running.some((x) => x.id === of) ? of : '';
  const run = async (what: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await what();
      poll.reload();
      return true;
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
      return false;
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <Trouble poll={poll} />
      {running.length > 0 && (
        <div className="pad drill-list">
          <strong>{w.running}</strong>
          {running.map((x) => (
            <div key={x.id}>
              <span>
                <b>{d.drill.mark}.</b> {x.name}
              </span>
              {editor && (
                <Button icon={Square} loading={busy} onClick={() => void run(() => endDrill(x.id))}>
                  {d.drill.stop}
                </Button>
              )}
            </div>
          ))}
        </div>
      )}
      {editor && (
        <form
          className="pad stack"
          onSubmit={(e) => {
            e.preventDefault();
            if (text.trim() && (about || !running.length)) void run(() => writeDown(text.trim(), about === REAL ? undefined : about)).then((ok) => ok && setText(''));
          }}
        >
          <textarea className="jm-input" rows={2} maxLength={2000} value={text} aria-label={d.journal.field} placeholder={d.journal.field} onChange={(e) => setText(e.target.value)} />
          {running.length > 0 && text.trim() && (
            <Select label={d.journal.which} value={about} onChange={setOf} options={[{ value: '', label: '—' }, ...running.map((x) => ({ value: x.id, label: `${d.drill.mark}. ${x.name}` })), { value: REAL, label: d.journal.real }]} />
          )}
          <div className="drill-list__do">
            <Button variant="primary" type="submit" icon={PenLine} loading={busy} disabled={!text.trim() || (running.length > 0 && !about)}>
              {d.journal.add}
            </Button>
            {!form && (
              <Button icon={Siren} onClick={() => setForm({ kind: 'earthquake', km: '20' })}>
                {w.begin}
              </Button>
            )}
          </div>
        </form>
      )}
      {form && (
        <form
          className="pad stack"
          onSubmit={(e) => {
            e.preventDefault();
            const at = mapState.get().map?.camera().center;
            if (at) void run(() => startDrill({ name: d.one[form.kind], kind: form.kind, position: at, km: Number(form.km) })).then((ok) => ok && setForm(null));
          }}
        >
          <Select label={w.eventKind} value={form.kind} onChange={(kind) => setForm({ ...form, kind })} options={SCENES.map((k) => ({ value: k, label: d.one[k] }))} />
          <label className="jm-field">
            <span className="jm-field__label">{w.radius}</span>
            <input className="jm-input" type="number" min={1} max={500} required value={form.km} onChange={(e) => setForm({ ...form, km: e.target.value })} />
          </label>
          <p className="muted small">
            {w.where}. {d.drill.checkText}
          </p>
          <Button variant="primary" type="submit" icon={Siren} loading={busy}>
            {w.begin}
          </Button>
        </form>
      )}
      {!poll.data ? (
        poll.error ? <Failure error={poll.error} retry={poll.reload} /> : <ListSkeleton rows={5} />
      ) : !poll.data.length ? (
        <State icon={ScrollText} title={d.journal.empty} text={d.journal.emptyText} />
      ) : (
        <ul className="journal" aria-label={d.journal.title}>
          {poll.data.map((e) => (
            <li key={e.id} data-drill={e.drill || undefined}>
              <span className="muted small">
                {dayTime(lang, e.at)} · {e.by}
              </span>
              <span>{entryText(e, lang)}</span>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
