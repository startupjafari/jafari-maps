import type { LngLat } from '@jafari/maps';
import { Button } from '@jafari/maps-ui';
import { Eye, LocateFixed, Satellite as Icon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useState } from 'react';
import { useLang } from '../../i18n';
import { ownerCode } from '../../i18n/flyers';
import { type PassesDict, passesDict } from '../../i18n/passes';
import { date, dayTime, num } from '../../i18n/plural';
import { nearestSettlement } from '../../lib/api';
import { can, useDataset, useLoad } from '../../lib/data';
import type { Satellite } from '../../lib/flyers';
import { useFormat } from '../../lib/format';
import { formatCoords } from '../../lib/geo';
import { go } from '../../lib/nav';
import { getPasses, height, otherClock, type Pass, type Passes, side, sorted, told, type Who } from '../../lib/passes';
import { countryAt } from '../../lib/world';
import { useMap } from '../../map/controller';
import { locate, useMe } from '../../map/me';
import { SourceLine, useNow } from '../layers/Fresh';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { chosen } from './store';
import './sky.css';

/** The nearest town names a place that nobody has chosen, unless it is farther than this, metres. */
const NEAR = 30_000;
const FEW = 4;

const nameOf = (w: Who, c: PassesDict) => (w.kind !== 'station' ? w.name : w.name.startsWith('ISS (') ? c.names.iss : w.name.startsWith('CSS (') ? c.names.css : w.name);

/** "Today at 19:42", by the clock of the reader. */
function useWhen() {
  const lang = useLang();
  const c = passesDict[lang];
  return (ms: number, now: number) => {
    const time = new Date(ms).toTimeString().slice(0, 5);
    const day = date(lang, ms);
    if (day === date(lang, now)) return c.today(time);
    const next = new Date(now);
    next.setDate(next.getDate() + 1);
    return day === date(lang, next.getTime()) ? c.tomorrow(time) : dayTime(lang, ms);
  };
}

/** "Today at 19:42, 4 min, from the west to the south-east, high". */
function useWords() {
  const c = passesDict[useLang()];
  const f = useFormat();
  const when = useWhen();
  return (p: Pass, now: number) => {
    const { start, highest, end } = told(p);
    const going = !start || start.time <= now;
    const last = end && (end.time - (going ? now : start.time)) / 1000;
    const [from, to] = [start && side(start.azimuth), end && side(end.azimuth)];
    return [
      going ? c.now : when(start.time, now),
      last !== null && (going ? c.left(f.duration(last)) : f.duration(last)),
      from !== null && to !== null && (from === to ? c.stays(from) : c.way(from, to)),
      c.heights[height(highest.elevation)],
      !p.eye && p.lit && c.lit,
    ].filter(Boolean).join(', ');
  };
}

function Body({ pass: p, title, now }: { pass: Pass; title?: string; now: number }) {
  const c = passesDict[useLang()];
  const words = useWords()(p, now);
  return (
    <>
      {p.eye ? <Eye size={20} aria-hidden className="pass__eye" /> : <Icon size={20} aria-hidden />}
      <span className="row__text">
        {title && <span className="row__title">{title}</span>}
        <span className={title ? 'row__sub pass__words' : 'pass__words'}>{words}</span>
        {p.eye && <span className="pass__seen">{c.eye}</span>}
      </span>
    </>
  );
}

function Notes({ at, seen, data }: { at: LngLat; seen: boolean; data: Passes }) {
  const c = passesDict[useLang()];
  const text = [seen && c.clear, otherClock(at[0]) && c.clock].filter(Boolean).join(' ');
  return (
    <>
      {text && <p className="muted small">{text}</p>}
      {data.source && <SourceLine source={data.source} />}
    </>
  );
}

/** Of the card of a place. Nothing at all while the source is off or not heard of yet. */
export function PassesHere({ point, name }: { point: LngLat; name: string }) {
  const lang = useLang();
  const c = passesDict[lang];
  const id = useId();
  const now = useNow();
  const [all, setAll] = useState(false);
  const at: LngLat = [Number(point[0].toFixed(2)), Number(point[1].toFixed(2))];
  const { data } = useLoad(`passes ${at}`, async (s) => {
    const country = await countryAt(at, s).catch(() => null);
    return getPasses(at, null, s, country && ownerCode(country));
  });
  if (!data) return null;
  const { seen, rest } = sorted(data.passes, now);
  const list = [...seen, ...rest];
  const shown = all ? list : list.slice(0, FEW);
  return (
    <section className="section" aria-labelledby={id}>
      <h3 id={id}>{c.here}</h3>
      {!list.length && !data.always.length && <p className="muted">{data.outdated.length && data.to <= now ? c.old : c.nobody(dayTime(lang, data.to))}</p>}
      {list.length > 0 && (
        <ul className="list list--bleed">
          {shown.map((p) => (
            <li key={`${p.id} ${p.highest.time}`}>
              <button
                type="button"
                className="row"
                onClick={() => {
                  chosen.now = { id: p.id, at, name };
                  go({ panel: 'flyer', flyer: { kind: 'satellite', id: String(p.id) } });
                }}
              >
                <Body pass={p} title={nameOf(p, c)} now={now} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {list.length > shown.length && (
        <Button variant="secondary" onClick={() => setAll(true)}>
          {c.all(num(lang, list.length - shown.length))}
        </Button>
      )}
      {data.always.length > 0 && (
        <p className="small">
          {c.always}: {data.always.map((a) => `${nameOf(a, c)} ${c.stays(side(a.azimuth))}, ${c.heights[height(a.elevation)]}`).join('; ')}.
        </p>
      )}
      <Notes at={at} seen={seen.length > 0} data={data} />
    </section>
  );
}

/** Where the map was when the card was opened: the way to the satellite moves it. */
export function useCenter(id: string): LngLat | null {
  const map = useMap();
  const [center, setCenter] = useState<{ id: string; at: LngLat } | null>(null);
  useEffect(() => {
    if (map) setCenter((c) => (c?.id === id ? c : { id, at: map.camera().center }));
  }, [map, id]);
  return center?.id === id ? center.at : null;
}

/** Of the card of a satellite: for the place it was opened from, for where the reader is, or for the centre of the map. */
export function PassesOf({ satellite: s, center }: { satellite: Satellite; center: LngLat | null }) {
  const lang = useLang();
  const c = passesDict[lang];
  const dataset = useDataset();
  const me = useMe((m) => m.position);
  const from = chosen.now?.id === s.id ? chosen.now : null;
  const exact = from?.at ?? me ?? center;
  // Ten kilometres are enough here, and the server need not know more of where somebody is.
  const digits = from ? 2 : 1;
  const at = exact && ([Number(exact[0].toFixed(digits)), Number(exact[1].toFixed(digits))] as LngLat);
  const unnamed = !from && !me && at;
  const near = useLoad(unnamed && can(dataset, 'search') ? `${dataset!.id} town ${at} ${lang}` : null, (x) => nearestSettlement(at!, lang, dataset!.id, x));
  const { data, error, loading, reload } = useLoad(at ? `passes ${s.id} ${at}` : null, (x) => getPasses(at!, s.id, x));
  if (!at || (!loading && !error && !data)) return null;
  const town = near.data && near.data.distance! < NEAR ? near.data.name : null;
  const title = from ? c.over(from.name) : me ? c.overYou : c.over(town ?? formatCoords(at, 1));
  return (
    <Framed title={title}>
      {unnamed && <p className="muted small">{c.center}</p>}
      {error ? <Failure error={error} retry={reload} /> : !data ? <ListSkeleton rows={3} /> : <Nearest data={data} at={at} station={s.kind === 'station'} />}
      {unnamed && (
        <Button variant="secondary" icon={LocateFixed} onClick={() => void locate()}>
          {c.mine}
        </Button>
      )}
    </Framed>
  );
}

function Framed({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section className="section" aria-labelledby={id}>
      <h3 id={id}>{title}</h3>
      {children}
    </section>
  );
}

function Nearest({ data, at, station }: { data: Passes; at: LngLat; station: boolean }) {
  const lang = useLang();
  const c = passesDict[lang];
  const now = useNow();
  const { seen, rest } = sorted(data.passes, now);
  const until = dayTime(lang, data.to);
  const still = data.always[0];
  if (still) return <p>{`${c.always}: ${c.stays(side(still.azimuth))}, ${c.heights[height(still.elevation)]}.`}</p>;
  if (data.outdated.length) return <p className="muted">{c.old}</p>;
  if (!seen.length && !rest.length) return <p className="muted">{c.none(until)}</p>;
  return (
    <>
      {station && !seen.length && <p className="muted">{c.noneSeen(until)}</p>}
      <ul className="list list--bleed">
        {(seen.length ? seen : rest).slice(0, 3).map((p) => (
          <li key={p.highest.time} className="row">
            <Body pass={p} now={now} />
          </li>
        ))}
      </ul>
      <Notes at={at} seen={seen.length > 0} data={{ ...data, source: null }} />
    </>
  );
}
