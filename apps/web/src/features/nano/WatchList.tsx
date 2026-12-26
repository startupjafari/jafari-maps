import { Button } from '@jafari/maps-ui';
import { X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useLang } from '../../i18n';
import { watchDict } from '../../i18n/nano-watch';
import { canEditLayers, useSession } from '../../lib/session';
import { deleteWatch, getWatches, type Watch } from '../command/model';
import { AROUND, HAZARDS } from './mine-events';
import { farOf } from './mine-words';
import { stopWatching } from './watch';
import { useWatch, type Watching } from './watch-store';
import './watch.css';

/** Everything that is watched, with a way to stop it: of this browser, and all rules of the server for those who may change them. */
export default function WatchList() {
  const lang = useLang();
  const d = watchDict[lang];
  const list = useWatch((s) => s.list);
  const editor = useSession((s) => canEditLayers(s.user));
  const [rules, setRules] = useState<Watch[]>([]);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!editor) return;
    const ctl = new AbortController();
    getWatches(ctl.signal).then(setRules, () => !ctl.signal.aborted && setFailed(true));
    return () => ctl.abort();
  }, [editor, list]);
  const others = rules.filter((r) => !list.some((w) => w.rules.includes(r.id)));
  const about = (w: Watching) => w.hazards.map((h) => d.rule(d.what[h], farOf(lang, w.layer ? Math.min(500, w.km ?? AROUND[h].km) : (w.km ?? AROUND[h].km)), '')).join(', ');
  const kinds = (r: Watch) => HAZARDS.filter((h) => !r.kinds.length || r.kinds.includes(AROUND[h].kind)).map((h) => d.what[h]).join(', ');
  const fail = () => setFailed(true);
  const line = (id: string, name: string, text: string, stop: () => Promise<unknown>) => (
    <li key={id}>
      <div>
        <strong>{name}</strong>
        <span>{text}</span>
      </div>
      <Button variant="ghost" aria-label={d.removeName(name)} onClick={() => void stop().catch(fail)}>
        <X size={18} aria-hidden />
        {d.remove}
      </Button>
    </li>
  );
  return (
    <div className="watch">
      {failed && <p role="alert">{d.failed}</p>}
      {!list.length && !others.length && !failed && <p>{d.emptyText}</p>}
      <ul>
        {list.map((w) => line(w.id, w.name, `${about(w)} · ${w.rules.length ? d.onServer : d.inBrowser}`, () => stopWatching(w)))}
        {others.map((r) => line(r.id, r.name, `${kinds(r)} · ${d.onServerBy(r.author)}`, () => deleteWatch(r.id).then(() => setRules((all) => all.filter((x) => x.id !== r.id)))))}
      </ul>
    </div>
  );
}
