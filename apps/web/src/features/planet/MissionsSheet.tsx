import { Note, State } from '@jafari/maps-ui';
import { ChevronDown, Rocket } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useLang } from '../../i18n';
import { date } from '../../i18n/plural';
import { useFormat } from '../../lib/format';
import { useStore } from '../../lib/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { ToggleTile } from '../ToggleTile';
import { type Landing, type Orbit, type RoverTrack, say } from './api';
import { goTo, useBody, useWords, zoomOn } from './body';
import { distance } from './geo';
import { chosen, useMissions } from './missions';
import { placeAt, since, until } from './ephemeris';
import { useMoment } from './moment';
import { SourceFact } from './Source';
import { FlyThere } from './Stand';
import { useAmount, usePlace } from './words';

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
          {data.tracks.length > 0 && (
            <section className="themes">
              <h3>{c.missions.tracks}</h3>
              <ul>
                {data.tracks.map((x) => (
                  <Track key={x.id} track={x} />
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

function Site({ site: l }: { site: Landing }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const place = usePlace();
  const { radius } = useBody();
  const when = l.date === null ? c.missions.noDate : date(lang, l.date);
  const kind = l.kind && (c.missions.ends[l.kind] ?? l.kind);
  return (
    <Entry id={l.id} title={say(l.names, lang, l.id)} sub={[when, say(l.operator, lang)].filter(Boolean).join(', ')} onOpen={() => goTo(l.position, 7, radius)}>
      {say(l.description, lang) && <p className="small">{say(l.description, lang)}</p>}
      <dl className="facts facts--flush">
        <Line label={c.missions.date}>{when}</Line>
        <Line label={c.missions.operator}>{say(l.operator, lang) || c.noData}</Line>
        <Line label={c.missions.end}>{kind || c.noData}</Line>
        <Line label={c.coords}>
          <span className="jm-num">{place(l.position, 4)}</span>
          {l.accuracy_m !== null && <span className="cap muted small">{c.missions.accuracy(amount(l.accuracy_m, 'm'))}</span>}
        </Line>
        <Line label={c.source}>
          <SourceFact source={l.source} full />
        </Line>
      </dl>
      <FlyThere at={l.position} zoom={12} />
    </Entry>
  );
}

function Track({ track: x }: { track: RoverTrack }) {
  const c = useWords();
  const lang = useLang();
  const f = useFormat();
  const { radius } = useBody();
  const drawn = x.line.reduce((s, p, i) => (i ? s + distance(x.line[i - 1]!, p, radius) : 0), 0);
  const show = () => {
    const middle = x.line[x.line.length >> 1]!;
    goTo(middle, zoomOn(middle, 2 * Math.max(...x.line.map((p) => distance(middle, p, radius)), 50), radius), radius);
  };
  const span = [x.from, x.to].flatMap((v) => (v === null ? [] : [date(lang, v)])).join(' – ');
  return (
    <Entry id={x.id} title={say(x.names, lang, x.id)} sub={x.length_m === null ? c.missions.drawn(f.distance(drawn)) : f.length(x.length_m)} onOpen={show}>
      <dl className="facts facts--flush">
        <Line label={c.missions.way}>
          {x.length_m === null ? c.noData : f.length(x.length_m)}
          <span className="cap muted small">{c.missions.drawn(f.length(drawn))}</span>
        </Line>
        <Line label={c.missions.date}>{span || c.noData}</Line>
        <Line label={c.source}>
          <SourceFact source={x.source} full />
        </Line>
      </dl>
      <FlyThere at={x.line[0]!} zoom={13} />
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
          const now = placeAt(o.track, at);
          return (
            <ToggleTile
              key={o.id}
              label={say(o.names, lang, o.id)}
              hint={now ? (now.km === null ? undefined : c.missions.height(amount(now.km, 'km', 0))) : c.missions.ended}
              checked={on.includes(o.id)}
              onChange={(yes) => chosen.set({ orbits: yes ? [...on, o.id] : on.filter((x) => x !== o.id) })}
            />
          );
        })}
      </div>
      {list.map((o) => (
        <p key={o.id} className="muted small">
          {say(o.names, lang, o.id)}: {c.missions.valid(date(lang, since(o.track)), date(lang, until(o.track)))} <SourceFact source={o.source} />
        </p>
      ))}
    </div>
  );
}
