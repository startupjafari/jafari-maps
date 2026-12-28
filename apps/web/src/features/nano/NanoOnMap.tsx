import type { Language } from '@jafari/maps';
import { Button, IconButton } from '@jafari/maps-ui';
import { Activity, ArrowUp, CircleDot, CircleHelp, Columns2, Download, FileText, Flame, Landmark, type LucideIcon, Mountain, Pause, Play, RotateCcw, Rocket, Satellite, SkipForward, Snowflake, Square, Sun, Thermometer, X } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { nanoDict } from '../../i18n/nano';
import { bodyDict } from '../../i18n/nano-body';
import { selfDict } from '../../i18n/nano-self';
import { keepDict } from '../../i18n/nano-story';
import { num } from '../../i18n/plural';
import { api } from '../../lib/api';
import { nav, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { mapState, useMap } from '../../map/controller';
import { followCatalog } from '../layers/store';
import { dropReport, useReport } from '../report/store';
import AnswerCard from './AnswerCard';
import { Aura, Flash, launch, Orb, Rise, useBeacon } from './Aura';
import { type Fact, factText } from './facts';
import FilmPanel from './FilmPanel';
import Foot from './Foot';
import { isFilming, useFilm } from './film-store';
import Ideas from './Ideas';
import KeepButtons, { SavedList } from './KeepButtons';
import Next from './Next';
import { samplesOf } from './samples';
import { ofWorld, useSaved } from './saved';
import { again, closeNano, greet, halt, isMoving, leaveShow, openLinked, pause, show, skip } from './show';
import OwnFile, { OwnOnMap, OwnPlate } from './OwnFile';
import { useOwn } from './own-store';
import { loadDesk, useDesk } from './self-desk';
import Steps from './Steps';
import { FALL, LEAST } from './swarm';
import { nano, type Stop, useNano } from './store';
import VoiceButtons, { VoiceSwitch } from './VoiceButtons';
import Waiting, { Working } from './Waiting';
import { stopListening } from './voice-listen';
import { WatchPlate } from './WatchOnMap';
import { misheard, stopSpeaking } from './voice-speak';
import './nano.css';

/** Whose map it is over: `null` is the Earth. */
const useWorld = () => useStore(mapState, (s) => s.world);

/** Jafari Nano: a panel on the left with the answers and, at its lower edge, the line to ask in; on a phone the same card stands below. */
export default function NanoOnMap() {
  const open = useNano((s) => s.open);
  const map = useMap();
  const linked = useNav((n) => n.ask);
  useEffect(() => {
    if (!map || !linked) return;
    nav.set({ ask: null });
    openLinked(linked);
  }, [map, linked]);
  return open ? <Nano /> : null;
}

function Nano() {
  const phase = useNano((s) => s.phase);
  const text = useNano((s) => s.text);
  const answer = useNano((s) => s.answer);
  const steps = useNano((s) => s.steps !== null);
  const calm = useNano((s) => s.calm);
  const d = nanoDict[useLang()];
  useEffect(followCatalog, []);
  useEffect(() => {
    // Wakes the model while the request is being written.
    api<{ ready: boolean }>('/assistant').then((a) => nano.set({ down: !a.ready }), () => nano.set({ down: true }));
    void loadDesk();
    greet();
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
      if (['idle', 'done'].includes(nano.get().phase) && !isMoving() && !isFilming()) closeNano();
      else halt();
    };
    // Before the keys of the map and of the sheets.
    addEventListener('keydown', key, true);
    return () => removeEventListener('keydown', key, true);
  }, []);
  const filming = useFilm((s) => s.step === 'preparing');
  const busy = phase === 'thinking' || phase === 'looking' || filming;
  // When it is found the lights fall together while the camera is already on its way.
  const [falling, setFalling] = useState(false);
  useEffect(() => {
    if (!busy) return;
    setFalling(true);
    const begun = performance.now();
    return () => void setTimeout(() => ['thinking', 'looking'].includes(nano.get().phase) || setFalling(false), FALL + Math.max(0, LEAST - performance.now() + begun) + 120);
  }, [busy]);
  // A sheet of another tool takes the place of the panel: what is shown there ends.
  const sheet = useNav((n) => n.panel);
  useEffect(() => {
    if (sheet && ['thinking', 'looking', 'show'].includes(nano.get().phase) && document.querySelector(".sheet[data-side='left']")) halt();
  }, [sheet]);
  const calmNow = !busy && (phase === 'idle' || phase === 'done');
  // A file of the user and what is watched have places of the Earth.
  const earth = useWorld() === null;
  const own = useOwn((s) => !!s.name) && earth;
  return (
    <section className="nano" data-phase={phase} data-calm={calm || undefined} aria-label={d.title}>
      <Aura />
      <Flash />
      {earth && <OwnOnMap />}
      {(busy || falling) && <Waiting key={text} found={!busy} />}
      <div className="nano__body">
        <div className="nano__panel">
          <Head />
          {steps && <Steps />}
          {!busy && earth && <WatchPlate />}
          {busy ? <Working /> : answer ? <AnswerCard answer={answer} /> : phase === 'show' || phase === 'done' ? <Words /> : !own && <Start />}
          {calmNow && earth && <OwnPlate />}
          <Ask busy={busy} calm={calmNow} />
        </div>
      </div>
    </section>
  );
}

/** In the order of the examples. */
const SAMPLE: readonly [LucideIcon, string][] = [[Activity, '#ff7a6b'], [Mountain, '#7fd4ff'], [Flame, '#ff9b54'], [Landmark, '#35c99a'], [Columns2, '#8f7bff'], [Satellite, '#6ca8ff']];
const BODY_SAMPLE: typeof SAMPLE = [[Mountain, '#7fd4ff'], [Snowflake, '#6ca8ff'], [Thermometer, '#ff9b54'], [Rocket, '#ff7a6b'], [CircleDot, '#35c99a'], [Sun, '#f5b942']];

/** Whose panel it is, what it can do, and the way out. */
function Head() {
  const d = nanoDict[useLang()];
  return (
    <header className="nano__head">
      <Orb />
      <strong>{d.title}</strong>
      <IconButton label={d.skills} icon={CircleHelp} onClick={() => void show(d.skills)} />
      <IconButton label={d.close} icon={X} onClick={closeNano} />
    </header>
  );
}

/** Before the first request: what was kept, and examples to press. */
function Start() {
  const lang = useLang();
  const d = nanoDict[lang];
  const journal = useDesk((s) => s.journal);
  const world = useWorld();
  const saved = ofWorld(useSaved(), world).length > 0;
  const samples: { text: string; ready?: ReturnType<typeof samplesOf>[number]['ready'] }[] = world ? (bodyDict[lang].examples[world] ?? []).map((text) => ({ text })) : samplesOf(lang);
  const line = () => document.querySelector('.nano__line');
  return (
    <div className="nano__start">
      {saved && <h3>{keepDict[lang].saved}</h3>}
      <SavedList />
      <h3>{d.examples}</h3>
      <ul className="nano__samples" aria-label={d.examples}>
        {samples.map(({ text, ready }, i) => {
          const [Icon, hue] = (world ? BODY_SAMPLE : SAMPLE)[i]!;
          return (
            <li key={text}>
              <button
                type="button"
                style={{ '--hue': hue, '--i': i } as CSSProperties}
                onClick={() => {
                  launch(text, line());
                  void show(text, ready);
                }}
              >
                <Icon size={20} aria-hidden />
                {text}
              </button>
            </li>
          );
        })}
      </ul>
      {journal && <p className="nano__note">{selfDict[lang].journalOn}</p>}
    </div>
  );
}

/** The line at the lower edge of the panel, always in the same place: also while it is looked for and shown. */
function Ask({ busy, calm }: { busy: boolean; calm: boolean }) {
  const lang = useLang();
  const d = nanoDict[lang];
  const { problem, down, phase, ms, draft } = useNano((s) => s);
  const earth = useWorld() === null;
  const [text, setText] = useState(() => draft || misheard());
  useEffect(() => void (draft && setText(draft)), [draft]);
  const field = useRef<HTMLTextAreaElement>(null);
  const form = useRef<HTMLFormElement>(null);
  const opened = useRef(false);
  useEffect(() => {
    if (!calm) return;
    // What was heard wrong is given back to be corrected.
    const heard = misheard();
    if (heard) setText((t) => t || heard);
    // At once when the panel opens; later only if the user is not busy with something else.
    if (!opened.current || document.activeElement === document.body) field.current?.focus({ preventScroll: true });
    opened.current = true;
  }, [calm]);
  // Three lines are seen while they are written; browsers that do not grow a field by themselves are told how high it is.
  useLayoutEffect(() => {
    const el = field.current;
    if (!el || CSS.supports('field-sizing', 'content')) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight}px`;
  }, [text]);
  const send = () => {
    const what = text.trim();
    if (!what) return;
    // The line stays while the camera moves: the next word may be said at once.
    setText('');
    launch(what, form.current);
    void show(what);
  };
  return (
    <div className="nano__ask">
      {draft && draft === text && <p className="nano__note" role="status">{keepDict[lang].linked}</p>}
      {problem && <p className="nano__problem" role="alert">{typeof problem === 'string' ? d[problem] : 'say' in problem ? problem.say : d.notFound(problem.missing)}</p>}
      <form
        ref={form}
        className="nano__line"
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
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
        {earth && <OwnFile />}
        <VoiceButtons
          send={(what) => {
            launch(what, form.current);
            void show(what);
          }}
          draft={(what) => {
            setText(what);
            field.current?.focus();
          }}
        />
        <VoiceSwitch />
        {busy && !text.trim() ? (
          <button type="button" className="nano__send" aria-label={d.stop} data-tip={d.stop} onClick={halt}>
            <Square size={16} fill="currentcolor" aria-hidden />
          </button>
        ) : (
          <button type="submit" className="nano__send" aria-label={d.send} data-tip={d.send} disabled={!text.trim()}>
            <ArrowUp size={20} aria-hidden />
          </button>
        )}
      </form>
      {down ? <p className="nano__note">{d.rules}</p> : ms !== null && phase === 'done' && <p className="nano__note">{d.understood(num(lang, ms / 1000, 1, 1))}</p>}
    </div>
  );
}

function Words() {
  const lang = useLang();
  const d = nanoDict[lang];
  const { stops, index, there, paused, phase, versus, text } = useNano((s) => s);
  const making = useReport((s) => s);
  const earth = useWorld() === null;
  const filming = useFilm((s) => s.step !== null);
  const stop = stops[index];
  useBeacon(stop?.place && stop.place.class !== 'country' ? stop.place.at : null);
  if (!stop) return null;
  const done = phase === 'done';
  const busy = making.step === 'shots' || making.step === 'data';
  const last = [...stops].reverse().find((s) => s.place)?.place;
  return (
    <div className="nano__words" data-there={there || undefined}>
      <span key={stop.key} className="nano__shine" aria-hidden />
      <div className="nano__scroll" tabIndex={0} role="group" aria-label={stop.title}>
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
            <h2 aria-live="polite"><Rise text={stop.title} /></h2>
          </div>
          {there && stop.say && <p className="nano__say">{stop.say}</p>}
          {there && stop.facts.length > 0 && <Facts key={`${stop.key} facts`} facts={stop.facts} />}
          {there && stop.note && <p className="nano__source">{stop.note}</p>}
        </>
      )}
      {!done && stops.length > 1 && (
        <ol className="road" aria-hidden>
          {stops.map((s, i) => (
            <li key={s.key} data-state={i < index ? 'done' : i === index ? 'now' : 'later'}>
              {s.title}
            </li>
          ))}
        </ol>
      )}
      {(done || (there && stops.length === 1)) && !filming && !busy && !stop.place?.facts && <Ideas place={last ?? undefined} asked={text} />}
      <Foot />
      {making.step && <p className="nano__making" role="status">{making.step === 'ready' ? d.pdf.ready : making.step === 'failed' ? d.pdf.failed : d.pdf[making.step]}</p>}
      </div>
      <div className="nano__do">
        {done && filming ? (
          <FilmPanel />
        ) : done ? (
          <>
            <Next />
            {making.url && (
              <a className="jm-btn jm-btn--primary" href={making.url} download={making.file}>
                <Download size={18} aria-hidden />
                {d.pdf.save}
              </a>
            )}
            {last && earth && !making.url && (
              <Button variant="primary" icon={FileText} onClick={() => void reportOn(last)}>
                {d.report}
              </Button>
            )}
            {text && !making.step && (
              <IconButton label={d.again} icon={RotateCcw} onClick={again} />
            )}
            {!making.step && <KeepButtons />}
          </>
        ) : (
          <>
            {!busy && <IconButton label={paused ? d.resume : d.pause} icon={paused ? Play : Pause} onClick={() => pause(!paused)} />}
            {!busy && index < stops.length - 1 && <IconButton label={d.next} icon={SkipForward} onClick={skip} />}
            <IconButton label={d.stop} icon={X} onClick={() => (busy ? closeNano() : halt())} />
          </>
        )}
      </div>
    </div>
  );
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
