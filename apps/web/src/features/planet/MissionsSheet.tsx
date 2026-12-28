import type { LngLat } from '@jafari/maps';
import { Note, State } from '@jafari/maps-ui';
import { ChevronDown, Rocket } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useLang } from '../../i18n';
import { date } from '../../i18n/plural';
import { usePlace } from '../../lib/place';
import { useFormat } from '../../lib/format';
import { useStore } from '../../lib/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { ToggleTile } from '../ToggleTile';
import { type Landing, type Orbit, type RoverTrack, say, type Unplaced as UnplacedSite, type Untracked } from './api';
import { goTo, useBody, useWords, zoomOn } from './body';
import { distance } from './geo';
import { chosen, useMissions } from './missions';
import { craftAt, since, until } from './ephemeris';
import { useMoment } from './moment';
import { SourceFact } from './Source';
import { FlyThere } from './Stand';
import { useAmount } from './words';

/** Who has been there, how far the rovers went, and what flies around now if it is known. */
export default function MissionsSheet({ onClose }: { onClose(): void }) {
  const c = useWords();
  const { data, error, reload, waiting } = useMissions();
  const { sky } = useBody();
  const landings = [...(data?.landings ?? [])].sort((a, b) => (a.date ?? Infinity) - (b.date ?? Infinity));
  const orbits = sky.data?.orbits ?? [];
  return (
    <Sheet id="missions" title={c.missions.title} heading={data && <p className="muted">{c.missions.count(landings.length)}</p>} onClose={onClose}>
      {error ? (
        <Failure error={error} retry={reload} waiting={waiting} />
      ) : !data ? (
        <ListSkeleton rows={8} />
      ) : (
        <>
          <Orbits list={orbits} />
          {data.tracks.length + data.untracked.length > 0 && (
            <section className="themes">
              <h3>{c.missions.tracks}</h3>
              <ul>
                {data.tracks.map((x) => (
                  <Track key={x.id} track={x} mission={landings.find((l) => l.id === x.mission)} />
                ))}
                {data.untracked.map((x) => (
                  <Untold key={x.id} rover={x} />
                ))}
              </ul>
            </section>
          )}
          <section className="themes">
            <h3>{c.missions.landings}</h3>
            {landings.length ? (
              <ul>
                {landings.map((l) => (
                  <Site key={l.id} site={l} />
                ))}
              </ul>
            ) : (
              <State icon={Rocket} title={c.missions.none} />
            )}
          </section>
          {data.unplaced.length > 0 && (
            <section className="themes">
              <h3>{c.missions.unplaced}</h3>
              <ul>
                {data.unplaced.map((x) => (
                  <Unplaced key={x.id} site={x} />
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </Sheet>
  );
}

const Line = ({ label, children }: { label: string; children: React.ReactNode }) => (
  <div className="fact">
    <dt>{label}</dt>
    <dd>{children}</dd>
  </div>
);

/** A row that opens under itself; the map shows the same one. */
function Entry({ id, title, sub, onOpen, children }: { id: string; title: string; sub: string; onOpen(): void; children: React.ReactNode }) {
  const open = useStore(chosen, (s) => s.id === id);
  const row = useRef<HTMLLIElement>(null);
  // It may have been chosen on the map, far from what the list shows.
  useEffect(() => {
    if (open) row.current?.scrollIntoView({ block: 'nearest' });
  }, [open]);
  return (
    <li ref={row} className="theme">
      <button type="button" className="row" aria-expanded={open} onClick={() => (chosen.set({ id: open ? null : id }), open || onOpen())}>
        <span className="row__text">
          <span className="row__title">{title}</span>
          <span className="row__sub">{sub}</span>
        </span>
        <ChevronDown size={18} aria-hidden className="entry__mark" />
      </button>
      {open && <div className="theme__more-body">{children}</div>}
    </li>
  );
}

/** The place, how it was found and how surely. */
function Place({ at, accuracy, sure }: { at: LngLat; accuracy: number | null; sure: Landing['confidence'] }) {
  const c = useWords();
  const amount = useAmount();
  const place = usePlace();
  return (
    <Line label={c.coords}>
      <span className="jm-num">{place(at, 4)}</span>
      <span className="cap muted small">
        {sure && `${c.sure[sure]}, `}
        {accuracy === null ? c.missions.noAccuracy : c.missions.accuracy(amount(accuracy, 'm'))}
      </span>
    </Line>
  );
}

function Site({ site: l }: { site: Landing }) {
  const c = useWords();
  const lang = useLang();
  const { radius } = useBody();
  const when = l.date === null ? c.missions.noDate : date(lang, l.date);
  return (
    <Entry id={l.id} title={say(l.names, lang, l.id)} sub={[when, l.operator].filter(Boolean).join(', ')} onOpen={() => goTo(l.position, 7, radius)}>
      {say(l.note, lang) && <p className="small">{say(l.note, lang)}</p>}
      <dl className="facts facts--flush">
        <Line label={c.missions.date}>{when}</Line>
        <Line label={c.missions.operator}>{l.operator ?? c.noData}</Line>
        <Line label={c.missions.what}>{say(l.kind, lang) || c.noData}</Line>
        <Line label={c.missions.end}>{say(l.outcome, lang) || c.noData}</Line>
        <Place at={l.position} accuracy={l.accuracy_m} sure={l.confidence} />
        {l.things.length > 0 && <Line label={c.missions.beside}>{l.things.map((o) => say(o.names, lang, o.id)).join(', ')}</Line>}
        <Line label={c.missions.placeSource}>
          <SourceFact source={l.source} full />
        </Line>
        {l.facts.length > 0 && (
          <Line label={c.missions.factSource}>
            {l.facts.map((s, i) => (
              <span key={i} className="cap">
                <SourceFact source={s} />
              </span>
            ))}
          </Line>
        )}
      </dl>
      <FlyThere at={l.position} zoom={12} />
    </Entry>
  );
}

function Track({ track: x, mission }: { track: RoverTrack; mission: Landing | undefined }) {
  const c = useWords();
  const lang = useLang();
  const f = useFormat();
  const amount = useAmount();
  const { radius } = useBody();
  const all = x.lines.flat();
  const middle = all[all.length >> 1]!;
  const show = () => goTo(middle, zoomOn(2 * Math.max(...all.map((p) => distance(middle, p, radius)), 50), radius), radius);
  const title = mission ? say(mission.names, lang, x.mission) : x.mission;
  return (
    <Entry id={x.id} title={x.eva === null ? title : c.missions.eva(title, x.eva)} sub={[say(x.kind, lang), x.drawn_m !== null && f.distance(x.drawn_m)].filter(Boolean).join(', ')} onOpen={show}>
      {say(x.method, lang) && <p className="small">{say(x.method, lang)}</p>}
      {say(x.note, lang) && <Note tone="warning">{say(x.note, lang)}</Note>}
      <dl className="facts facts--flush">
        <Line label={c.missions.drawn}>{x.drawn_m === null ? c.noData : f.length(x.drawn_m)}</Line>
        <Line label={c.missions.exact}>
          {x.accuracy_m === null ? c.missions.noAccuracy : amount(x.accuracy_m, 'm')}
          {x.confidence && <span className="cap muted small">{c.sure[x.confidence]}</span>}
        </Line>
        <Line label={c.source}>
          <SourceFact source={x.source} full />
        </Line>
      </dl>
      <FlyThere at={middle} zoom={13} />
    </Entry>
  );
}

/** A rover without a line on the map: it is said why. */
function Untold({ rover: x }: { rover: Untracked }) {
  const c = useWords();
  const lang = useLang();
  const place = usePlace();
  const { radius } = useBody();
  return (
    <Entry id={`rover/${x.id}`} title={say(x.names, lang, x.id)} sub={c.missions.noWay} onOpen={() => x.start && goTo(x.start, 9, radius)}>
      <Note>{say(x.reason, lang)}</Note>
      {x.start && (
        <dl className="facts facts--flush">
          <Line label={c.missions.start}>
            <span className="jm-num">{place(x.start, 4)}</span>
          </Line>
        </dl>
      )}
    </Entry>
  );
}

function Unplaced({ site: x }: { site: UnplacedSite }) {
  const c = useWords();
  const lang = useLang();
  return (
    <Entry id={`site/${x.id}`} title={say(x.names, lang, x.id)} sub={x.date === null ? c.missions.noDate : date(lang, x.date)} onOpen={() => {}}>
      <Note>{say(x.reason, lang)}</Note>
    </Entry>
  );
}

/** Orbits end with their tables: where a craft is now is said only while they last. */
function Orbits({ list }: { list: readonly Orbit[] }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const on = useStore(chosen, (s) => s.orbits);
  const at = useMoment();
  const { radius } = useBody();
  if (!list.length)
    return (
      <div className="section">
        <h3>{c.missions.orbits}</h3>
        <Note>{c.missions.noOrbits}</Note>
      </div>
    );
  return (
    <div className="section">
      <h3>{c.missions.orbits}</h3>
      <div className="tiles">
        {list.map((o) => {
          const now = craftAt(o.way, at, radius);
          return (
            <ToggleTile
              key={o.id}
              label={say(o.names, lang, o.id)}
              hint={now ? c.missions.height(amount(now.km, 'km', 0)) : c.missions.ended}
              checked={on.includes(o.id)}
              onChange={(yes) => chosen.set({ orbits: yes ? [...on, o.id] : on.filter((x) => x !== o.id) })}
            />
          );
        })}
      </div>
      {list.map((o) => (
        <p key={o.id} className="muted small">
          {say(o.names, lang, o.id)}: {c.missions.valid(date(lang, since(o.way)), date(lang, until(o.way)))}
          {o.tracked !== null && at > o.tracked && ` ${c.missions.predicted(date(lang, o.tracked))}`} <SourceFact source={o.source} />
        </p>
      ))}
    </div>
  );
}
