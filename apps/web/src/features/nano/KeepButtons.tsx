import { IconButton } from '@jafari/maps-ui';
import { Check, Link, Pencil, Star, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { keepDict } from '../../i18n/nano-story';
import { FilmButton } from './FilmPanel';
import { canShare, isKept, LONGEST, ofWorld, removeSaved, rename, type Saved, shareAsk, toggleKept, useSaved } from './saved';
import { useStore } from '../../lib/store';
import { mapState } from '../../map/controller';
import { show } from './show';
import { useNano } from './store';
import './saved.css';

/** What is on the screen now: to keep it, and to give it to somebody. */
export default function KeepButtons() {
  const lang = useLang();
  const d = keepDict[lang];
  const ask = useNano((s) => s.ask);
  const own = useNano((s) => !!s.answer?.own || s.stops.some((x) => x.place?.facts));
  const list = useSaved();
  const world = useStore(mapState, (s) => s.world);
  if (!ask) return world ? null : <FilmButton />;
  const on = isKept(list, ask);
  return (
    <>
      {!world && <FilmButton />}
      <IconButton className="nano__star" label={on ? d.drop : d.keep} icon={Star} aria-pressed={on} onClick={() => toggleKept(ask)} />
      {canShare(ask) && !own && <IconButton label={d.share} icon={Link} onClick={() => void shareAsk(ask, lang)} />}
    </>
  );
}

/** Beside the examples: a press shows, and on request each can be renamed or deleted. */
export function SavedList() {
  const d = keepDict[useLang()];
  const world = useStore(mapState, (s) => s.world);
  const list = ofWorld(useSaved(), world);
  const [editing, setEditing] = useState(false);
  if (!list.length) return null;
  if (editing)
    return (
      <div className="nano__edit">
        <ul aria-label={d.saved}>
          {list.map((x, i) => (
            <Row key={`${i} ${x.text}`} x={x} />
          ))}
        </ul>
        <button type="button" className="nano__done" onClick={() => setEditing(false)}>
          <Check size={18} aria-hidden />
          {d.finish}
        </button>
      </div>
    );
  return (
    <ul className="nano__samples nano__saved" aria-label={d.saved}>
      {list.map((x, i) => (
        <li key={`${i} ${x.text}`}>
          <button type="button" onClick={() => void show(x.text, x.plan, { text: x.text, ...(x.plan && { plan: x.plan }), ...(x.own && { own: true }), ...(x.body && { body: x.body }) })}>
            <Star size={16} aria-hidden />
            <span>{x.name}</span>
          </button>
        </li>
      ))}
      <li>
        <button type="button" aria-label={d.edit} data-tip={d.edit} onClick={() => setEditing(true)}>
          <Pencil size={16} aria-hidden />
        </button>
      </li>
    </ul>
  );
}

function Row({ x }: { x: Saved }) {
  const d = keepDict[useLang()];
  const [name, setName] = useState(x.name);
  return (
    <li>
      <input
        className="jm-input"
        value={name}
        maxLength={LONGEST}
        aria-label={d.name(x.name)}
        onChange={(e) => setName(e.target.value)}
        onBlur={() => name !== x.name && rename(x, name)}
        onKeyDown={(e) => e.key === 'Enter' && !e.nativeEvent.isComposing && e.currentTarget.blur()}
      />
      <IconButton label={d.remove(x.name)} icon={Trash2} onClick={() => removeSaved(x)} />
    </li>
  );
}
