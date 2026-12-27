import { Button } from '@jafari/maps-ui';
import { ArrowRight, Check, Circle, CircleDot, Pause, X } from 'lucide-react';
import { useEffect } from 'react';
import { useLang } from '../../i18n';
import { selfDict } from '../../i18n/nano-self';
import { isFilming } from './film-store';
import { QUICK } from './self-parts';
import { stepOn } from './show';
import { nano, useNano } from './store';
import { isSpeaking } from './voice-speak';
import './self.css';

/** How long what has come is looked at before the next order, ms. */
const LOOK = 6000;
const GLANCE = 1200;

const stop = () => {
  const { steps } = nano.get();
  if (steps && !steps.held) nano.set({ steps: { ...steps, held: true } });
};

/** Several orders of one request: which are done, which is on, and the way on to the next. A touch of the map or a word in the line stops it. */
export default function Steps() {
  const d = selfDict[useLang()];
  const steps = useNano((s) => s.steps);
  const phase = useNano((s) => s.phase);
  const problem = useNano((s) => s.problem);
  const held = !!steps?.held;
  const at = steps?.at ?? 0;
  // Stopped before the flight has begun: nothing is shown, and the rest still waits.
  const over = phase === 'done' || (phase === 'idle' && (problem !== null || held));
  const more = !!steps && at + 1 < steps.list.length;
  const several = steps !== null;
  useEffect(() => {
    if (!several) return;
    const hold = (e: Event) => void (e.target instanceof Element && e.target.closest('#map, #nano-input') && stop());
    for (const e of ['pointerdown', 'wheel', 'input'] as const) document.addEventListener(e, hold, { capture: true, passive: true });
    return () => {
      for (const e of ['pointerdown', 'wheel', 'input'] as const) document.removeEventListener(e, hold, { capture: true });
    };
  }, [several]);
  useEffect(() => {
    if (!steps || !over || !more || held) return;
    let left = QUICK.test(steps.list[at]!) ? GLANCE : LOOK;
    const timer = setInterval(() => {
      if (isSpeaking() || isFilming() || document.hidden) return;
      left -= 200;
      if (left > 0) return;
      clearInterval(timer);
      stepOn();
    }, 200);
    return () => clearInterval(timer);
  }, [steps, over, more, held, at]);
  if (!steps) return null;
  return (
    <div className="steps" role="group" aria-label={d.steps}>
      <ol>
        {steps.list.map((text, i) => {
          const bad = steps.bad.includes(i) || (i === at && over && problem !== null);
          const done = i < at || (i === at && phase === 'done');
          const Icon = bad ? X : done ? Check : i === at ? CircleDot : Circle;
          return (
            <li key={`${i} ${text}`} data-state={bad ? 'bad' : done ? 'done' : i === at ? 'now' : 'later'} aria-current={i === at ? 'step' : undefined}>
              <Icon size={16} aria-hidden />
              <span>{text}</span>
              {(bad || done) && <span className="jm-sr">{bad ? d.stepBad : d.stepOk}</span>}
            </li>
          );
        })}
      </ol>
      {more && over && (
        <Button variant="secondary" icon={held ? ArrowRight : Pause} onClick={() => (held ? stepOn() : stop())}>
          {held ? d.goOn : d.hold}
        </Button>
      )}
    </div>
  );
}
