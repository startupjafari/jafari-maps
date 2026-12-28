import { Button, IconButton, Skeleton, State } from '@jafari/maps-ui';
import { Crosshair, SatelliteDish, Share2 } from 'lucide-react';
import { useEffect } from 'react';
import { useLang, useT } from '../../i18n';
import { flyersDict, ownerName, siteName } from '../../i18n/flyers';
import { num } from '../../i18n/plural';
import { useLoad } from '../../lib/data';
import { type Aircraft, getSatellite, orbital, title } from '../../lib/flyers';
import { useFormat } from '../../lib/format';
import { exact, relative } from '../../lib/freshness';
import { formatCoords } from '../../lib/geo';
import { type Flyer, nav, refine, SKY_OF } from '../../lib/nav';
import { share } from '../../lib/share';
import { SourceLine, useNow } from '../layers/Fresh';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { why } from './FlyersBar';
import { Loading, Now, Row, useFind, usePlace, useUnits } from './parts';
import { PassesOf, useCenter } from './Passes';
import { OfShip } from './ShipSheet';
import { useSky } from './store';
import './sky.css';

export default function FlyerSheet({ flyer, onClose }: { flyer: Flyer; onClose(): void }) {
  // By a link the card may come without what it is about.
  useEffect(() => {
    const what = SKY_OF[flyer.kind];
    const { sky } = nav.get();
    if (!sky[what]) refine({ sky: { ...sky, [what]: true } });
  }, [flyer.kind]);
  if (flyer.kind === 'ship') return <OfShip id={flyer.id} onClose={onClose} />;
  return flyer.kind === 'satellite' ? <OfSatellite id={flyer.id} onClose={onClose} /> : <OfAircraft id={flyer.id} onClose={onClose} />;
}

function OfSatellite({ id, onClose }: { id: string; onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const c = flyersDict[lang];
  const f = useFormat();
  const u = useUnits();
  useNow();
  const { satellites, noSatellites } = useSky((s) => s);
  const s = satellites?.byId.get(Number(id));
  const place = usePlace(s ? { kind: 'satellite', key: s.id } : null);
  const { data, error, reload } = useLoad(s ? `satellite ${id}` : null, (signal) => getSatellite(id, signal));
  const center = useCenter(id);
  const find = useFind(id, place, (z) => Math.min(z, 3));
  const close = { id: `satellite/${id}`, onClose };
  if (!s) {
    if (satellites) return <Sheet {...close} title={c.noSatellite}><State icon={SatelliteDish} title={c.noSatellite} text={c.noSatelliteText} /></Sheet>;
    if (noSatellites) return <Sheet {...close} title={c.satellites}><State icon={SatelliteDish} title={c.satellites} text={why(noSatellites, c)} /></Sheet>;
    return <Loading {...close} />;
  }
  return (
    <Sheet {...close} title={s.name} heading={<p className="muted">{c.one[s.kind]}</p>} actions={<IconButton label={t.object.share} icon={Share2} onClick={() => void share(s.name)} />}>
      <Now all={[[c.altitude, place ? u.km(place.altitude) : '—'], [c.speed, place ? u.kmh(orbital(place.altitude, s.orbit.motion)) : '—']]} />
      <div className="pad actions">
        <Button variant="primary" icon={Crosshair} disabled={!place} onClick={find}>
          {c.find}
        </Button>
      </div>
      <PassesOf satellite={s} center={center} />
      <dl className="facts">
        <Row label={c.over}>{place && <span className="jm-num">{formatCoords(place.position, 2)}</span>}</Row>
        {data && (
          <>
            <Row label={c.owner}>{ownerName(data.owner, lang)}</Row>
            <Row label={c.status}>{data.status && c.statuses[data.status]}</Row>
            <Row label={c.launched}>{data.launched && exact(Date.parse(`${data.launched}T00:00:00Z`), lang)}</Row>
            <Row label={c.site}>{siteName(data.site, lang)}</Row>
            <Row label={c.period}>{data.period !== null && f.duration(data.period * 60)}</Row>
            <Row label={c.range}>{data.perigee !== null && data.apogee !== null && <span className="jm-num">{data.perigee === data.apogee ? u.km(data.apogee * 1000) : `${num(lang, data.perigee)}–${u.km(data.apogee * 1000)}`}</span>}</Row>
            <Row label={c.inclination}>{data.inclination !== null && <span className="jm-num">{num(lang, data.inclination, 1)}°</span>}</Row>
          </>
        )}
        <Row label={c.number}><span className="jm-num">{id}</span></Row>
        {data && (
          <>
            <Row label={c.designator}>{data.designator && <span className="jm-num">{data.designator}</span>}</Row>
            <Row label={c.epoch}>{data.epoch !== null && relative(data.epoch, t, lang)}</Row>
          </>
        )}
      </dl>
      {!data && !error && <div className="pad stack" role="status" aria-label={t.app.loading}><Skeleton width="80%" /><Skeleton width="55%" /></div>}
      {error && <Failure error={error} retry={reload} />}
      {satellites?.source && <div className="pad stack stack--tight"><SourceLine source={satellites.source} /></div>}
    </Sheet>
  );
}

function OfAircraft({ id, onClose }: { id: string; onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const c = flyersDict[lang];
  const u = useUnits();
  useNow();
  const { sight, known, noAircraft } = useSky((s) => s);
  const a: Aircraft | undefined = known.get(id);
  const place = usePlace(a ? { kind: 'aircraft', key: a.key } : null);
  const find = useFind(id, place, (z) => Math.max(z, 7));
  const close = { id: `aircraft/${id}`, onClose };
  if (!a) {
    if (!sight && !noAircraft) return <Loading {...close} />;
    return <Sheet {...close} title={c.aircraft}><State icon={SatelliteDish} title={c.gone} text={c.goneText} /></Sheet>;
  }
  const side = a.course === null ? null : c.sides[Math.round(a.course / 45) % 8];
  const alarm = a.squawk && c.emergency[a.squawk];
  const altitude = place?.altitude ?? a.altitude;
  return (
    <Sheet {...close} title={title(a)} heading={<p className="muted">{[a.description, a.military ? c.one.military : a.description ? '' : c.one.aircraft].filter(Boolean).join(', ')}</p>} actions={<IconButton label={t.object.share} icon={Share2} onClick={() => void share(title(a))} />}>
      <Now all={[[c.altitude, a.ground ? c.ground : a.altitude === null || altitude === null ? '—' : u.m(altitude)], [c.speed, a.speed === null ? '—' : u.kmh(a.speed)]]} />
      <div className="pad actions">
        <Button variant="primary" icon={Crosshair} disabled={!place} onClick={find}>
          {c.find}
        </Button>
      </div>
      <dl className="facts">
        <Row label={c.operator}>{a.operator}</Row>
        <Row label={c.registration}>{a.registration}</Row>
        <Row label={c.model}>{a.model}</Row>
        <Row label={c.course}>{side && <span className="jm-num">{num(lang, a.course!)}°, {side}</span>}</Row>
        {!a.ground && a.climb !== null && (Math.abs(a.climb) < 0.8 ? <Row label={c.climb}>{c.level}</Row> : <Row label={a.climb > 0 ? c.climb : c.sink}><span className="jm-num">{u.with_(Math.abs(a.climb), 'm/s', 1)}</span></Row>)}
        <Row label={c.over}><span className="jm-num">{formatCoords(place?.position ?? a.position, 3)}</span></Row>
        <Row label={c.outside}>{a.outside !== null && <span className="jm-num">{num(lang, a.outside).replace(/^-/, '\u2212')} °C</span>}</Row>
        <Row label={c.squawk}>{a.squawk && <span className="jm-num">{a.squawk}{alarm && `: ${alarm}`}</span>}</Row>
        <Row label={c.address}><span className="jm-num">{a.id.toUpperCase()}</span></Row>
        <Row label={c.heardAt}>{relative(a.time * 1000, t, lang)}</Row>
      </dl>
      {sight?.source && <div className="pad stack stack--tight"><SourceLine source={sight.source} /></div>}
    </Sheet>
  );
}
