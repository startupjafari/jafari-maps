import { Button, IconButton } from '@jafari/maps-ui';
import { useEffect, useRef } from 'react';
import { ChevronRight, Copy, FileText, MapPin, RotateCcw, Sparkles, X } from 'lucide-react';
import { useLang } from '../../i18n';
import { answersDict } from '../../i18n/nano-answers';
import { isPhone } from '../../lib/media';
import { copy } from '../../lib/share';
import { useMap } from '../../map/controller';
import { useReport } from '../report/store';
import type { Place } from './facts';
import { makeRoom } from './room';
import FilmPanel from './FilmPanel';
import Foot from './Foot';
import { Rise } from './Aura';
import { useFilm } from './film-store';
import KeepButtons from './KeepButtons';
import { again, halt, show } from './show';
import Next from './Next';
import { useNano } from './store';
import type { Answer } from './turns';
import { did } from './undo';
import './answer.css';

/** The whole answer as it is pasted into a letter. */
const asText = (a: Answer, model: string): string => [a.title, a.text, ...(a.rows ?? []).map((r) => `${r.name}: ${r.value}`), a.model && model, a.note, ...(a.more ?? []).map((m) => `\n${asText(m, model)}`)].filter(Boolean).join('\n');
/** How near a place is looked at. */
const zoomOf = (p: Place) => (p.class === 'peak' ? 11.5 : p.class === 'event' || p.class === 'volcano' ? 7 : p.facts ? 15 : 10);

/** Height of the line to ask in on a phone with its gap, px. */
const LINE = 128;

function Rows({ rows, fly }: { rows: NonNullable<Answer['rows']>; fly(p: Place): void }) {
  const d = answersDict[useLang()];
  return (
    <ol className="answer__rows">
      {rows.map((r, i) => {
        const cells = (
          <>
            <span className="answer__name">{r.name}</span>
            <span className="answer__value jm-num">{r.value}</span>
          </>
        );
        return (
          <li key={`${i} ${r.name}`}>
            {r.place ? (
              <button type="button" onClick={() => fly(r.place!)} data-tip={d.fly(r.place.name)}>
                <MapPin size={16} aria-hidden />
                {cells}
              </button>
            ) : r.run || r.ask ? (
              <button type="button" onClick={() => (r.run ? r.run() : void show(r.ask!))}>
                {cells}
                <ChevronRight size={16} aria-hidden />
              </button>
            ) : (
              <div>{cells}</div>
            )}
          </li>
        );
      })}
    </ol>
  );
}

/** The answer to another question of the same phrase. */
function More({ answer, fly }: { answer: Answer; fly(p: Place): void }) {
  const lang = useLang();
  const View = answer.view;
  return (
    <section className="answer__more">
      <h3>{answer.title}</h3>
      {answer.model && <p className="answer__model"><Sparkles size={16} aria-hidden />{answersDict[lang].model}</p>}
      {answer.text && <p>{answer.text}</p>}
      {!!answer.rows?.length && <Rows rows={answer.rows} fly={fly} />}
      {View && <View />}
      {answer.note && <p className="nano__source">{answer.note}</p>}
    </section>
  );
}

/** An answer in words over the map. */
export default function AnswerCard({ answer }: { answer: Answer }) {
  const lang = useLang();
  const d = answersDict[lang];
  const map = useMap();
  const asked = useNano((s) => s.text);
  const showing = useNano((s) => s.phase === 'show');
  const place = useNano((s) => s.stops.find((x) => x.place && x.place.class !== 'event')?.place);
  const making = useReport((s) => s.step);
  const filming = useFilm((s) => s.step !== null);
  const card = useRef<HTMLElement>(null);
  // On a phone what is shown stands above the card, however tall it is. The points of a file are framed by themselves.
  useEffect(() => {
    const el = card.current;
    const area = document.getElementById('map');
    if (!map || !el || !area || answer.own || !isPhone()) return;
    // While it is shown the line to ask in is away; after it comes back under the card and lifts it.
    const free = area.getBoundingClientRect().bottom - (el.closest('.nano__panel') ?? el).getBoundingClientRect().top + (showing ? LINE : 0);
    makeRoom(map, { bottom: Math.round(Math.min(area.clientHeight * 0.8, Math.max(0, free))) });
  }, [map, answer, showing]);
  const fly = (p: Place) => {
    if (!map) return;
    const camera = map.camera();
    did({ what: p.name, map: true, undo: () => map.flyTo(camera) });
    // The show would go on to its next place.
    if (showing) halt();
    if (p.bounds) map.fitBounds(p.bounds, { padding: 60 });
    else map.flyTo({ center: p.at, zoom: zoomOf(p) });
  };
  const View = answer.view;
  const Lead = answer.lead;
  return (
    <article ref={card} className="nano__answer" data-model={answer.model || undefined}>
      <span key={answer.title} className="nano__shine" aria-hidden />
      <div className="nano__scroll answer__scroll" tabIndex={0} role="group" aria-label={answer.title}>
        <div className="nano__title">
          {asked && <p>{asked}</p>}
          <h2 aria-live="polite"><Rise text={answer.title} /></h2>
        </div>
        {answer.model && (
          <p className="answer__model">
            <Sparkles size={16} aria-hidden />
            {d.model}
          </p>
        )}
        {Lead && <Lead />}
        {answer.text && <p>{answer.text}</p>}
        {!!answer.rows?.length && <Rows rows={answer.rows} fly={fly} />}
        {View && <View />}
        {answer.note && <p className="nano__source">{answer.note}</p>}
        {answer.more?.map((m) => <More key={m.title} answer={m} fly={fly} />)}
        <Foot />
      </div>
      {filming ? <div className="nano__do answer__do"><FilmPanel /></div> : <div className="nano__do answer__do">
        {!showing && <Next />}
        {!showing && answer.actions?.map((a, i) => (
          <Button key={a.label} variant={i ? 'secondary' : 'primary'} icon={a.icon} onClick={a.run}>
            {a.label}
          </Button>
        ))}
        {place && !answer.own && !answer.actions?.length && !showing && !making && (
          <Button variant="primary" icon={FileText} onClick={() => void import('./start').then((m) => m.reportOf(place))}>
            {d.report}
          </Button>
        )}
        {showing ? <IconButton label={d.stop} icon={X} onClick={halt} /> : <IconButton label={d.again} icon={RotateCcw} onClick={again} />}
        {!showing && <KeepButtons />}
        <IconButton label={d.copy} icon={Copy} onClick={() => void copy(asText(answer, d.model), d.copied)} />
      </div>}
    </article>
  );
}
