import { Button, IconButton, toast } from '@jafari/maps-ui';
import { Pencil, Play, Plus, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { selfDict } from '../../i18n/nano-self';
import { canEditLayers, useSession } from '../../lib/session';
import { type Command, deleteCommand, isTaken, saveCommand, useDesk } from './self-desk';
import { MOST_REQUESTS, requestsOf } from './self-commands';
import { show } from './show';
import { did } from './undo';
import './self.css';

/** What the organization runs by one name; an editor can change it here. */
export default function CommandsView() {
  const d = selfDict[useLang()];
  const list = useDesk((s) => s.commands);
  const editor = useSession((s) => canEditLayers(s.user));
  /** `null`: nothing is being written; an empty one is new. */
  const [draft, setDraft] = useState<Partial<Command> | null>(null);
  const remove = async (c: Command) => {
    try {
      await deleteCommand(c.id);
      did({ what: d.commandDeleted(c.name), undo: () => saveCommand(null, { name: c.name, requests: c.requests }) });
      toast(d.commandDeleted(c.name));
    } catch {
      toast(d.commandFailed, { tone: 'error' });
    }
  };
  if (draft) return <Edit draft={draft} done={() => setDraft(null)} />;
  return (
    <div className="commands">
      {!list.length && <p>{d.commandsNone}</p>}
      <ul>
        {list.map((c) => (
          <li key={c.id}>
            <button type="button" className="commands__run" onClick={() => void show(c.name)}>
              <Play size={16} aria-hidden />
              <span>
                <strong>{c.name}</strong>
                <span>
                  {d.asks(c.requests.length)}
                  {c.author && ` · ${c.author}`}
                </span>
              </span>
            </button>
            {editor && (
              <>
                <IconButton label={d.commandEdit(c.name)} icon={Pencil} onClick={() => setDraft(c)} />
                <IconButton label={d.commandDelete(c.name)} icon={Trash2} onClick={() => void remove(c)} />
              </>
            )}
          </li>
        ))}
      </ul>
      {editor ? (
        <Button variant="secondary" icon={Plus} onClick={() => setDraft({})}>
          {d.commandNew}
        </Button>
      ) : (
        <p>{d.commandsViewer}</p>
      )}
    </div>
  );
}

function Edit({ draft, done }: { draft: Partial<Command>; done(): void }) {
  const d = selfDict[useLang()];
  const [name, setName] = useState(draft.name ?? '');
  const [text, setText] = useState(draft.requests?.join('\n') ?? '');
  const [busy, setBusy] = useState(false);
  const requests = requestsOf(text.split('\n'));
  const save = async () => {
    setBusy(true);
    try {
      await saveCommand(draft.id ?? null, { name: name.trim(), requests });
      toast(d.commandSaved(name.trim()));
      done();
    } catch (e) {
      toast(isTaken(e) ? d.commandTaken : d.commandFailed, { tone: 'error' });
      setBusy(false);
    }
  };
  return (
    <form
      className="commands__edit"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <label>
        {d.commandName}
        <input className="jm-input" value={name} maxLength={60} required onChange={(e) => setName(e.target.value)} />
      </label>
      <label>
        {d.commandList}
        <textarea className="jm-input" value={text} rows={6} maxLength={MOST_REQUESTS * 300} required onChange={(e) => setText(e.target.value)} />
      </label>
      <div>
        <Button variant="primary" type="submit" disabled={busy || !name.trim() || !requests.length}>
          {d.commandSave}
        </Button>
        <Button variant="secondary" onClick={done}>
          {d.commandCancel}
        </Button>
      </div>
    </form>
  );
}
