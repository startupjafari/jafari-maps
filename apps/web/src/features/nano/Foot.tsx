import { toast } from '@jafari/maps-ui';
import { CircleHelp, ThumbsDown, ThumbsUp, Undo2 } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { selfDict } from '../../i18n/nano-self';
import { mayTell, rate, useDesk } from './self-desk';
import { show } from './show';
import { useNano } from './store';
import { useUndo } from './undo';
import './self.css';

/** Under what was told: why it is so, how to take it back, and whether it has helped. */
export default function Foot() {
  const d = selfDict[useLang()];
  const text = useNano((s) => s.text);
  const done = useNano((s) => s.phase === 'done');
  const own = useNano((s) => !!s.ask?.own || !!s.answer?.own || s.stops.some((x) => x.place?.facts));
  const kind = useNano((s) => (s.answer ? (s.answer.model ? 'model' : 'answer') : 'show'));
  const why = useNano((s) => !!s.answer?.how || !!s.answer?.note || !!s.answer?.model || s.stops.length > 0);
  const journal = useDesk((s) => s.journal);
  const last = useUndo();
  const [rated, setRated] = useState('');
  if (!done || !text) return null;
  const tell = async (good: boolean) => {
    setRated(text);
    try {
      toast((await rate(kind, good, mayTell(own, text) ? text : null)) ? d.thanksText : d.thanks);
    } catch {
      setRated('');
      toast(d.rateFailed, { tone: 'error' });
    }
  };
  return (
    <div className="foot">
      {why && (
        <button type="button" onClick={() => void show(d.whyAsk)}>
          <CircleHelp size={16} aria-hidden />
          {d.why}
        </button>
      )}
      {last && (
        <button type="button" onClick={() => void show(d.undo)} data-tip={last.what}>
          <Undo2 size={16} aria-hidden />
          {d.undo}
        </button>
      )}
      {rated !== text && (
        <span>
          {([true, false] as const).map((good) => (
            <button key={String(good)} type="button" aria-label={good ? d.good : d.bad} data-tip={journal && mayTell(own, text) ? `${good ? d.good : d.bad}. ${d.withText}` : good ? d.good : d.bad} onClick={() => void tell(good)}>
              {good ? <ThumbsUp size={16} aria-hidden /> : <ThumbsDown size={16} aria-hidden />}
            </button>
          ))}
        </span>
      )}
    </div>
  );
}
