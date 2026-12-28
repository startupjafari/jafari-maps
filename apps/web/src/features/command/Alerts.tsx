import { Button, Segmented, State, toast } from '@jafari/maps-ui';
import { BellOff, Check } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../i18n';
import { nameOf } from '../../lib/catalog';
import { explain } from '../../lib/errors';
import { relative } from '../../lib/freshness';
import { canEditLayers, useSession } from '../../lib/session';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { acknowledge, type Alert, ALERT_STATES, type AlertState, type EventSource, getAlerts } from './model';
import { KIND_ICONS, LevelTag, Rows, Trouble, useTitle } from './parts';
import { openEvent, usePoll, useServerNow, useWords } from './store';

const PAGE = 100;

/** Events that fitted a rule. The first who accepts an alert is recorded. */
export function Alerts({ sources, onChange }: { sources: readonly EventSource[]; onChange(): void }) {
  const w = useWords();
  const a = w.alerts;
  const [state, setState] = useState<AlertState>('open');
  const poll = usePoll(`alerts ${state}`, (s) => getAlerts(state, PAGE, s));
  const data = poll.old ? undefined : poll.data;
  return (
    <>
      <div className="pad">
        <Segmented<AlertState> label={a.state} value={state} options={ALERT_STATES.map((s) => ({ value: s, label: a.states[s] }))} onChange={setState} />
      </div>
      <Trouble poll={poll} />
      {!data ? (
        poll.error ? <Failure error={poll.error} retry={poll.reload} /> : <ListSkeleton rows={5} />
      ) : !data.alerts.length ? (
        <State icon={BellOff} title={a.empty[state]} text={a.emptyText} />
      ) : (
        <>
          <Rows label={w.tabs.alerts}>
            {data.alerts.map((x) => (
              <Row key={x.alert} alert={x} sources={sources} onDone={() => (poll.reload(), onChange())} />
            ))}
          </Rows>
          {data.next !== null && <p className="pad muted small hint">{a.first(data.alerts.length)}</p>}
        </>
      )}
    </>
  );
}

function Row({ alert: x, sources, onDone }: { alert: Alert; sources: readonly EventSource[]; onDone(): void }) {
  const w = useWords();
  const a = w.alerts;
  const t = useT();
  const lang = useLang();
  const now = useServerNow();
  const editor = useSession((s) => canEditLayers(s.user));
  const [busy, setBusy] = useState(false);
  const title = useTitle(sources)(x);
  const [Icon] = KIND_ICONS[x.kind];
  const ago = (ms: number) => relative(ms, t, lang, now);
  const where = nameOf(x.names, lang, '');
  const accept = async () => {
    setBusy(true);
    try {
      await acknowledge(x.alert);
      toast(a.done);
      onDone();
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    } finally {
      setBusy(false);
    }
  };
  return (
    <li className="command__alert">
      <button type="button" className="row command__event" data-level={x.level} onClick={() => openEvent(x)}>
        <Icon size={20} aria-hidden />
        <span className="row__text">
          <span className="row__title row__title--wrap">{title}</span>
          {where && <span className="row__sub">{where}</span>}
          <span className="command__meta">
            <LevelTag level={x.level} />
            <span>{ago(x.at)}</span>
          </span>
          <span className="command__meta">
            {x.watch ? a.by(x.watch) : a.gone}. {a.opened(ago(x.opened))}
            {x.raised !== null && `. ${a.raised(ago(x.raised))}`}
            {x.ended !== null && `. ${a.ended(ago(x.ended))}`}
          </span>
          {x.acked && <span className="command__meta">{a.acked(x.acked.by, ago(x.acked.at))}</span>}
        </span>
      </button>
      {!x.acked && editor && (
        <Button icon={Check} loading={busy} aria-label={`${a.ack}: ${title}`} onClick={accept}>
          {a.ack}
        </Button>
      )}
    </li>
  );
}
