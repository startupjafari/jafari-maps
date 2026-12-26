import { IconButton } from '@jafari/maps-ui';
import { ArrowUp, Mic, Volume2, VolumeOff, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { voiceDict, type VoiceDict } from '../../i18n/nano-voice';
import { api } from '../../lib/api';
import { useNano } from './store';
import { canListen, CannotHear, listen, startListening, stopListening } from './voice-listen';
import { askedAloud, canSpeak, followShow, hush, setAloud, useVoice, wake } from './voice-speak';
import './voice.css';

type Step = 'asking' | 'listening' | 'hearing' | 'reading';
const BARS = [0.45, 0.8, 1, 0.7, 0.4];

/** The microphone in the line. `send`: what was heard, to be shown as if it were typed. */
export default function VoiceButtons({ send }: { send: (text: string) => void }) {
  const lang = useLang();
  const d = voiceDict[lang];
  const hears = useVoice((s) => s.listen.includes(lang)) && canListen();
  const [step, setStep] = useState<Step | null>(null);
  const [problem, setProblem] = useState<keyof VoiceDict['problems'] | null>(null);
  const finish = useRef(() => {});
  const bars = useRef<HTMLSpanElement>(null);
  const button = useRef<HTMLSpanElement>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    followShow();
    return () => {
      alive.current = false;
      stopListening();
    };
  }, []);

  const start = async () => {
    const { signal, over } = startListening();
    // The answer will sound: only a press may let it.
    wake();
    hush();
    setProblem(null);
    setStep('asking');
    try {
      const l = await listen(signal, (level, speech) => {
        bars.current?.style.setProperty('--level', level.toFixed(2));
        if (alive.current && !signal.aborted) setStep((s) => (s === 'listening' && speech ? 'hearing' : s));
      });
      finish.current = l.finish;
      setStep('listening');
      const sound = await l.sound;
      if (signal.aborted) return;
      setStep('reading');
      const { text } = await api<{ text: string }>(`/voice/listen?lang=${lang}`, { method: 'POST', body: sound, signal });
      if (signal.aborted) return;
      if (!text) return setProblem('unclear');
      askedAloud(text);
      send(text);
    } catch (e) {
      if (!signal.aborted) setProblem(e instanceof CannotHear ? (e.why) : 'unavailable');
    } finally {
      over();
      if (alive.current) {
        setStep(null);
        // Focus was on what is gone now.
        requestAnimationFrame(() => document.activeElement === document.body && button.current?.querySelector('button')?.focus());
      }
    }
  };

  if (!hears) return null;
  return (
    <span className="voice" ref={button}>
      <IconButton label={d.speak} icon={Mic} onClick={() => void start()} />
      {step && (
        <span className="voice__ear" data-step={step} role="group" aria-label={d.speak}>
          <span className="voice__bars" ref={bars} aria-hidden>
            {BARS.map((k, i) => (
              <i key={i} style={{ '--k': k } as React.CSSProperties} />
            ))}
          </span>
          <span className="voice__state">
            <span role="status">{d[step]}</span>
            <small>{d.private}</small>
          </span>
          {(step === 'listening' || step === 'hearing') && (
            <button type="button" className="nano__send" aria-label={d.finish} data-tip={d.finish} onClick={() => finish.current()}>
              <ArrowUp size={20} aria-hidden />
            </button>
          )}
          <IconButton autoFocus label={d.cancel} icon={X} onClick={stopListening} />
        </span>
      )}
      {problem && !step && (
        <span className="voice__problem" role="alert">
          {d.problems[problem]}
        </span>
      )}
    </span>
  );
}

/** Whether answers are read aloud. Beside the numbers it is only a sign, below the line it has words. */
export function VoiceSwitch() {
  const lang = useLang();
  const d = voiceDict[lang];
  const on = useVoice((s) => s.on);
  // Read with the languages of the server, so that the voices of the device are asked again when they come.
  const can = useVoice((s) => s.speak) && canSpeak(lang);
  const inShow = useNano((s) => s.phase === 'show');
  useEffect(followShow, []);
  if (!can) return null;
  const Icon = on ? Volume2 : VolumeOff;
  if (inShow) return <IconButton label={d.aloud} icon={Icon} aria-pressed={on} onClick={() => setAloud(!on)} />;
  return (
    <button type="button" className="voice__switch" role="switch" aria-checked={on} onClick={() => setAloud(!on)}>
      <Icon size={18} aria-hidden />
      {d.aloud}
      <i aria-hidden />
    </button>
  );
}
