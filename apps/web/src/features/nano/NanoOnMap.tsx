import type { Language, LngLat } from '@jafari/maps';
import { Button, IconButton } from '@jafari/maps-ui';
import { ArrowUp, Download, FileText, Pause, Play, RotateCcw, SkipForward, Sparkles, X } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { nanoDict } from '../../i18n/nano';
import { num } from '../../i18n/plural';
import { api } from '../../lib/api';
import { useMap } from '../../map/controller';
import { followCatalog } from '../layers/store';
import { dropReport, useReport } from '../report/store';
import AnswerCard from './AnswerCard';
import { type Fact, factText } from './facts';
import { PEAKS, type Plan, WONDERS } from './plan';
import { again, closeNano, halt, isMoving, leaveShow, pause, show, skip } from './show';
import OwnFile, { OwnOnMap, OwnPlate } from './OwnFile';
import { nano, type Stop, useNano } from './store';
import VoiceButtons, { VoiceSwitch } from './VoiceButtons';
import { stopListening } from './voice-listen';
import { WatchPlate } from './WatchOnMap';
import { misheard, stopSpeaking } from './voice-speak';
import './nano.css';

/** Jafari Nano over the map: a line to ask in, and the words of the show. */
export default function NanoOnMap() {
  const open = useNano((s) => s.open);
  return open ? <Nano /> : null;
}

function Nano() {
  const phase = useNano((s) => s.phase);
  const answer = useNano((s) => s.answer);
  const d = nanoDict[useLang()];
  useEffect(followCatalog, []);
  useEffect(() => {
    // Wakes the model while the request is being written.
    api<{ ready: boolean }>('/assistant').then((a) => nano.set({ down: !a.ready }), () => nano.set({ down: true }));
    return () => {
      leaveShow();
      dropReport();
    };
  }, []);
  useEffect(() => {
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      e.preventDefault();
      // First the microphone, then the voice, and only then the camera and the words.
      if (stopListening() || stopSpeaking()) return;
      if (['idle', 'done'].includes(nano.get().phase) && !isMoving()) closeNano();
      else halt();
    };
    // Before the keys of the map and of the sheets.
    addEventListener('keydown', key, true);
    return () => removeEventListener('keydown', key, true);
  }, []);
  const busy = phase === 'thinking' || phase === 'looking';
  return (
    <section className="nano" data-phase={phase} aria-label={d.title}>
      <OwnOnMap />
      <div className="nano__body">
        <div className="nano__panel">
          <WatchPlate />
          {answer && !busy ? <AnswerCard answer={answer} /> : phase === 'show' || phase === 'done' ? <Words /> : null}
          {busy && <Thinking looking={phase === 'looking'} />}
          {(phase === 'idle' || phase === 'done') && <OwnPlate />}
        </div>
        {(phase === 'idle' || phase === 'done') && <Ask />}
      </div>
    </section>
  );
}

function Thinking({ looking }: { looking: boolean }) {
  const d = nanoDict[useLang()];
  const text = useNano((s) => s.text);
  return (
    <div className="nano__think">
      <span className="nano__orb" aria-hidden />
      <div>
        <p className="nano__said">{text}</p>
        <p role="status">{looking ? d.looking : d.thinking}</p>
      </div>
      <div className="nano__do">
        <IconButton label={d.stop} icon={X} onClick={halt} />
      </div>
    </div>
  );
}

const SAMPLES: readonly ['quakes' | 'peaks' | 'fires' | 'compare' | 'wonders' | 'satellites', Plan | null][] = [
  ['quakes', null],
  ['peaks', null],
  ['fires', { do: 'show', places: [], topic: 'fires' }],
  ['wonders', null],
  ['compare', null],
  ['satellites', { do: 'show', places: [], topic: 'satellites' }],
];
/** The names of the places in the examples, so that these need no model. */
const PLACES: Partial<Record<(typeof SAMPLES)[number][0], Record<Language, string[]>>> = {
  quakes: { ru: ['Япония'], kk: ['Жапония'], en: ['Japan'] },
  compare: { ru: ['Алматы', 'Астана'], kk: ['Алматы', 'Астана'], en: ['Almaty', 'Astana'] },
};

function Ask() {
  const lang = useLang();
  const d = nanoDict[lang];
  const { problem, down, phase, ms } = useNano((s) => s);
  const [text, setText] = useState(misheard);
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => field.current?.focus({ preventScroll: true }), []);
  const send = () => {
    const what = text.trim();
    if (!what) return;
    // The line stays while the camera moves: the next word may be said at once.
    setText('');
    void show(what);
  };
  const sample = (id: (typeof SAMPLES)[number][0], plan: Plan | null) => {
    const words = d.samples[id];
    if (id === 'peaks') return void show(words, { names: words, list: PEAKS });
    if (id === 'wonders') return void show(words, { names: words, list: WONDERS });
    const places = PLACES[id]?.[lang];
    void show(words, plan ?? { do: id === 'compare' ? 'compare' : 'show', places: places ?? [], topic: id === 'quakes' ? 'quakes' : null });
  };
  return (
    <div className="nano__ask">
      {problem && <p className="nano__problem" role="alert">{typeof problem === 'string' ? d[problem] : 'say' in problem ? problem.say : d.notFound(problem.missing)}</p>}
      <form
        className="nano__line"
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        <Sparkles size={20} aria-hidden />
        <textarea
          ref={field}
          id="nano-input"
          rows={1}
          maxLength={300}
          enterKeyHint="send"
          aria-label={d.placeholder}
          placeholder={d.placeholder}
          value={text}
          onChange={(e) => setText(e.target.value.replace(/\n/g, ' '))}
          onKeyDown={(e: KeyboardEvent) => {
            if (e.key !== 'Enter' || e.nativeEvent.isComposing) return;
            e.preventDefault();
            send();
          }}
        />
        <OwnFile />
        <VoiceButtons
          send={(what) => void show(what)}
          draft={(what) => {
            setText(what);
            field.current?.focus();
          }}
        />
        <VoiceSwitch />
        <button type="submit" className="nano__send" aria-label={d.send} data-tip={d.send} disabled={!text.trim()}>
          <ArrowUp size={20} aria-hidden />
        </button>
        <IconButton label={d.close} icon={X} onClick={closeNano} />
      </form>
      {phase === 'idle' && (
        <ul className="nano__samples" aria-label={d.examples}>
          {SAMPLES.map(([id, plan]) => (
            <li key={id}>
              <button type="button" onClick={() => sample(id, plan)}>
                {d.samples[id]}
              </button>
            </li>
          ))}
        </ul>
      )}
      {down ? <p className="nano__note">{d.rules}</p> : ms !== null && phase === 'done' && <p className="nano__note">{d.understood(num(lang, ms / 1000, 1, 1))}</p>}
    </div>
  );
}

function Words() {
  const lang = useLang();
  const d = nanoDict[lang];
  const { stops, index, there, paused, phase, versus, text } = useNano((s) => s);
  const making = useReport((s) => s);
  const stop = stops[index];
  useBeacon(stop?.place && stop.place.class !== 'country' ? stop.place.at : null);
  if (!stop) return null;
  const done = phase === 'done';
  const busy = making.step === 'shots' || making.step === 'data';
  const last = [...stops].reverse().find((s) => s.place)?.place;
  return (
    <div className="nano__words" data-there={there || undefined}>
      <div className="nano__scroll">
      {done && versus ? (
        <>
          <div className="nano__title">
            <p>{text}</p>
            <h2 aria-live="polite">{stops.map((s) => s.title).join(' — ')}</h2>
          </div>
          <Versus stops={stops} />
        </>
      ) : (
        <>
          {stops.length > 1 && !done && (
            <ol className="nano__steps" aria-hidden>
              {stops.map((s, i) => (
                <li key={s.key} data-on={i <= index || undefined} />
              ))}
            </ol>
          )}
          <div key={stop.key} className="nano__title">
            <p>
              {stop.sub}
              {stops.length > 1 && !done && <span className="jm-num"> · {d.step(index + 1, stops.length)}</span>}
            </p>
            <h2 aria-live="polite">{stop.title}</h2>
          </div>
          {there && stop.facts.length > 0 && <Facts key={`${stop.key} facts`} facts={stop.facts} />}
        </>
      )}
      {making.step && <p className="nano__making" role="status">{making.step === 'ready' ? d.pdf.ready : making.step === 'failed' ? d.pdf.failed : d.pdf[making.step]}</p>}
      </div>
      <div className="nano__do">
        {done ? (
          <>
            {making.url && (
              <a className="jm-btn jm-btn--primary" href={making.url} download={making.file}>
                <Download size={18} aria-hidden />
                {d.pdf.save}
              </a>
            )}
            {last && !making.url && (
              <Button variant="primary" icon={FileText} onClick={() => void reportOn(last)}>
                {d.report}
              </Button>
            )}
            {text && !making.step && (
              <IconButton label={d.again} icon={RotateCcw} onClick={again} />
            )}
          </>
        ) : (
          <>
            {!busy && <IconButton label={paused ? d.resume : d.pause} icon={paused ? Play : Pause} onClick={() => pause(!paused)} />}
            <VoiceSwitch />
            {!busy && index < stops.length - 1 && <IconButton label={d.next} icon={SkipForward} onClick={skip} />}
            <IconButton label={d.stop} icon={X} onClick={() => (busy ? closeNano() : halt())} />
          </>
        )}
      </div>
    </div>
  );
}

/** A light on the ground where the camera leads to. */
function useBeacon(at: LngLat | null) {
  const map = useMap();
  const [lon, lat] = at ?? [];
  useEffect(() => {
    if (!map || lon === undefined || lat === undefined) return;
    const element = document.createElement('span');
    element.className = 'nano__beacon';
    element.setAttribute('aria-hidden', 'true');
    const marker = map.addMarker({ position: [lon, lat], element, anchor: 'center' });
    return () => marker.remove();
  }, [map, lon, lat]);
}

async function reportOn(place: NonNullable<Stop['place']>) {
  const { reportOf } = await import('./start');
  await reportOf(place);
}

function Facts({ facts }: { facts: readonly Fact[] }) {
  const lang = useLang();
  return (
    <dl className="nano__facts">
      {facts.map((f, i) => (
        <div key={f.id} style={{ '--i': i } as CSSProperties}>
          <dt>
            {f.label}
            {f.note && <span>{f.note}</span>}
          </dt>
          <dd>
            <Rising fact={f} lang={lang} />
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** The number runs up to its value. Who listens instead of looking hears only the value. */
function Rising({ fact, lang }: { fact: Fact; lang: Language }) {
  const ref = useRef<HTMLElement>(null);
  const whole = factText(fact, lang);
  useEffect(() => {
    const el = ref.current!;
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const start = performance.now();
    let frame = 0;
    const step = (now: number) => {
      const k = Math.min(1, Math.max(0, now - start) / 1100);
      el.textContent = k < 1 ? factText(fact, lang, fact.value * (1 - (1 - k) ** 4)) : whole;
      if (k < 1) frame = requestAnimationFrame(step);
    };
    step(start);
    return () => {
      cancelAnimationFrame(frame);
      el.textContent = whole;
    };
  }, [whole]);
  return (
    <>
      <strong ref={ref} className="jm-num" aria-hidden>
        {whole}
      </strong>
      <span className="jm-sr">{whole}</span>
    </>
  );
}

/** The places of a comparison side by side, a row for what is known of any of them. */
function Versus({ stops }: { stops: readonly Stop[] }) {
  const lang = useLang();
  const rows = new Map(stops.flatMap((s) => s.facts.map((f) => [f.id, f.label] as const)));
  return (
    <table className="nano__versus">
      <thead>
        <tr>
          <td />
          {stops.map((s) => (
            <th key={s.key} scope="col">
              {s.title}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {[...rows].map(([id, label]) => {
          const values = stops.map((s) => s.facts.find((f) => f.id === id));
          return (
            <tr key={id}>
              <th scope="row">{label}</th>
              {values.map((f, i) => (
                <td key={stops[i]!.key} className="jm-num">
                  {f ? factText(f, lang) : '—'}
                </td>
              ))}
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
