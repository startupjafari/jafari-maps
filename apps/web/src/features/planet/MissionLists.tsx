import { Note } from '@jafari/maps-ui';
import { ChevronDown, Footprints, Orbit, Rocket } from 'lucide-react';
import { useEffect, useMemo, useRef } from 'react';
import { useLang } from '../../i18n';
import { date } from '../../i18n/plural';
import { usePlace } from '../../lib/place';
import { useFormat } from '../../lib/format';
import { useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { ToggleTile } from '../ToggleTile';
import { type Landing, type Missions, type Orbit as Craft, type RoverTrack, say, type Unplaced as UnplacedSite, type Untracked } from './api';
import { goTo, useBody, useWords, zoomOn } from './body';
import { distance } from './geo';
import { LandingFacts, LandingOrigin, Line } from './Landing';
import { LayerRow } from './LayerRow';
import { chosen, useMissions } from './missions';
import { More } from './More';
import { craftAt, since, until } from './ephemeris';
import { useMoment } from './moment';
import { SourceFact } from './Source';
import { LANDINGS, orbitKey, TRACKS, turn } from './store';
import { useAmount } from './words';

/** What of the missions the sheet of layers has open. */
export type Part = 'landings' | 'tracks' | 'orbits' | null;
export const partOf = (id: string | null, data: Missions | undefined): Part => (id !== null && (id.startsWith('rover/') || data?.tracks.some((x) => x.id === id)) ? 'tracks' : 'landings');

/** Who has been there, how far the rovers went, and what flies around now if it is known: switches of the map, and the lists under them. */
export function MissionLayers({ part, onPart }: { part: Part; onPart(p: Part): void }) {
  const c = useWords();
  const { data, error, reload, waiting } = useMissions();
  const { sky } = useBody();
  const on = useNav((n) => n.bodyLayers);
  const landings = useMemo(() => [...(data?.landings ?? [])].sort((a, b) => (a.date ?? Infinity) - (b.date ?? Infinity)), [data]);
  const orbits = sky.data?.orbits ?? [];
  const press = (p: Part) => onPart(part === p ? null : p);
  return (
    <section className="themes">
      <h3>{c.missions.title}</h3>
      {error && <Failure error={error} retry={reload} waiting={waiting} />}
      {!data && !error && <ListSkeleton rows={3} />}
      <ul>
        {data && (
          <LayerRow name={c.missions.landings} sub={landings.length ? c.missions.count(landings.length) : c.missions.none} icon={Rocket} on={LANDINGS in on} disabled={!landings.length} onTurn={(yes) => turn([LANDINGS], yes)} more={c.missions.list(c.missions.landings)} open={part === 'landings'} onOpen={() => press('landings')}>
            <ul className="within">
              {landings.map((l) => (
                <Site key={l.id} site={l} />
              ))}
            </ul>
            {data.unplaced.length > 0 && (
              <>
                <h4>{c.missions.unplaced}</h4>
                <ul className="within">
                  {data.unplaced.map((x) => (
                    <Unplaced key={x.id} site={x} />
                  ))}
                </ul>
              </>
            )}
          </LayerRow>
        )}
        {data && data.tracks.length + data.untracked.length > 0 && (
          <LayerRow name={c.missions.tracks} sub={c.missions.paths(data.tracks.length)} icon={Footprints} on={TRACKS in on} disabled={!data.tracks.length} onTurn={(yes) => turn([TRACKS], yes)} more={c.missions.list(c.missions.tracks)} open={part === 'tracks'} onOpen={() => press('tracks')}>
            <ul className="within">
              {data.tracks.map((x) => (
                <Track key={x.id} track={x} mission={landings.find((l) => l.id === x.mission)} />
              ))}
              {data.untracked.map((x) => (
                <Untold key={x.id} rover={x} />
              ))}
            </ul>
          </LayerRow>
        )}
        {sky.data && (
          <LayerRow name={c.missions.orbits} sub={orbits.length ? undefined : c.missions.noOrbits} icon={Orbit} on={orbits.some((o) => orbitKey(o.id) in on)} disabled={!orbits.length} onTurn={(yes) => turn(orbits.map((o) => orbitKey(o.id)), yes)} more={c.missions.list(c.missions.orbits)} open={part === 'orbits'} onOpen={() => press('orbits')}>
            <Orbits list={orbits} />
          </LayerRow>
        )}
      </ul>
    </section>
  );
}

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
  const { radius } = useBody();
  const when = l.date === null ? c.missions.noDate : date(lang, l.date);
  return (
    <Entry id={l.id} title={say(l.names, lang, l.id)} sub={[when, l.operator].filter(Boolean).join(', ')} onOpen={() => goTo(l.position, 7, radius)}>
      {say(l.note, lang) && <p className="small">{say(l.note, lang)}</p>}
      <dl className="facts facts--flush">
        <LandingFacts site={l} />
      </dl>
      <More>
        <LandingOrigin site={l} />
      </More>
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
      <p className="muted small wrap">
        {c.source}: <SourceFact source={x.source} />
      </p>
      <More>
        {say(x.method, lang) && <p className="small">{say(x.method, lang)}</p>}
        {say(x.note, lang) && <p className="small">{say(x.note, lang)}</p>}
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
      </More>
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
function Orbits({ list }: { list: readonly Craft[] }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const on = useNav((n) => n.bodyLayers);
  const at = useMoment();
  const { radius } = useBody();
  return (
    <>
      <div className="tiles">
        {list.map((o) => {
          const now = craftAt(o.way, at, radius);
          return (
            <ToggleTile
              key={o.id}
              label={say(o.names, lang, o.id)}
              hint={now ? c.missions.height(amount(now.km, 'km', 0)) : c.missions.ended}
              checked={orbitKey(o.id) in on}
              onChange={(yes) => turn([orbitKey(o.id)], yes)}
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
    </>
  );
}
