import { Button, IconButton, Skeleton, State } from '@jafari/maps-ui';
import type { FlyerPlace, FlyerRef } from '@jafari/maps';
import { Crosshair, SatelliteDish, Share2 } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { flyersDict, ownerName, siteName } from '../../i18n/flyers';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { useLoad } from '../../lib/data';
import { type Aircraft, getSatellite, orbital, title } from '../../lib/flyers';
import { useFormat } from '../../lib/format';
import { exact, relative } from '../../lib/freshness';
import { formatCoords } from '../../lib/geo';
import { type Flyer, nav, refine } from '../../lib/nav';
import { share } from '../../lib/share';
import { framing, useMap } from '../../map/controller';
import { SourceLine, useNow } from '../layers/Fresh';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { why } from './FlyersBar';
import { PassesOf, useCenter } from './Passes';
import { pressed, useSky } from './store';
import './sky.css';

/** Metres. */
const HIGH = 3_000_000;

/** Where it is, once a second. */
function usePlace(ref: FlyerRef | null) {
  const map = useMap();
  const [place, setPlace] = useState<FlyerPlace | null>(null);
  const [kind, key] = [ref?.kind, ref?.key];
  useEffect(() => {
    if (!map || !kind || key === undefined) return setPlace(null);
    const look = () => setPlace(map.flyer({ kind, key }));
    look();
    const timer = setInterval(look, 1000);
    return () => clearInterval(timer);
  }, [map, kind, key]);
  return place;
}

function useFind(id: string, place: FlyerPlace | null, zoom: (now: number) => number) {
  const map = useMap();
  const found = useRef<string | null>(null);
  const find = () => {
    if (!map || !place) return;
    const [lng, lat] = place.position;
    // From above a high one would be behind the camera: it is looked at from the side, with the whole Earth beside it.
    const high = place.altitude > HIGH;
    const wide = document.getElementById('map')!.clientWidth;
    const side = (wide * 0.34) / (81.5 * (1 + place.altitude / 6_371_000));
    map.flyTo({ center: high ? [((lng - 70 + 540) % 360) - 180, lat / 2] : [lng, lat], zoom: high ? Math.max(0, Math.log2(side)) : zoom(map.camera().zoom), bearing: 0, pitch: 0 });
  };
  // A card opened by a link has to show where its subject is; one that was pressed is in view already.
  useEffect(() => {
    if (!map || !place || found.current === id) return;
    found.current = id;
    if (pressed.id === id) return;
    if (place.altitude > HIGH) return find();
    const [x, y] = map.project(place.position);
    const pad = framing(0);
    const box = document.getElementById('map')!.getBoundingClientRect();
    if (!(x > pad.left && y > pad.top && x < box.width - pad.right && y < box.height - pad.bottom)) find();
  }, [map, place !== null, id]);
  return find;
}

const Row = ({ label, children }: { label: string; children: ReactNode }) =>
  children ? (
    <div className="fact">
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  ) : null;

export default function FlyerSheet({ flyer, onClose }: { flyer: Flyer; onClose(): void }) {
  // By a link the card may come without what it is about.
  useEffect(() => {
    const what = flyer.kind === 'satellite' ? 'satellites' : 'aircraft';
    const { sky } = nav.get();
    if (!sky[what]) refine({ sky: { ...sky, [what]: true } });
  }, [flyer.kind]);
  return flyer.kind === 'satellite' ? <OfSatellite id={flyer.id} onClose={onClose} /> : <OfAircraft id={flyer.id} onClose={onClose} />;
}

function Now({ altitude, speed }: { altitude: string; speed: string }) {
  const c = flyersDict[useLang()];
  return (
    <div className="sky-now" role="group" aria-label={c.now}>
      <div>
        <span className="muted small">{c.altitude}</span>
        <strong className="jm-num">{altitude}</strong>
      </div>
      <div>
        <span className="muted small">{c.speed}</span>
        <strong className="jm-num">{speed}</strong>
      </div>
    </div>
  );
}

function useUnits() {
  const lang = useLang();
  const with_ = (n: number, unit: string, digits = 0) => `${num(lang, n, digits).replace(/^-/, '\u2212')}\u00A0${unitName(unit, lang)}`;
  return {
    km: (m: number) => with_(m / 1000, 'km'),
    m: (m: number) => with_(Math.round(m / 10) * 10, 'm'),
    kmh: (ms: number) => with_(ms > 1000 ? Math.round((ms * 3.6) / 10) * 10 : ms * 3.6, 'km/h'),
    with_,
  };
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
      <Now altitude={place ? u.km(place.altitude) : '—'} speed={place ? u.kmh(orbital(place.altitude, s.orbit.motion)) : '—'} />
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

const Loading = ({ id, onClose }: { id: string; onClose(): void }) => {
  const t = useT();
  return (
    <Sheet id={id} title={t.app.loading} heading={<Skeleton width="60%" />} onClose={onClose}>
      <div className="pad stack" role="status" aria-label={t.app.loading}>
        <Skeleton height={56} />
        <Skeleton width="80%" />
      </div>
    </Sheet>
  );
};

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
      <Now altitude={a.ground ? c.ground : a.altitude === null || altitude === null ? '—' : u.m(altitude)} speed={a.speed === null ? '—' : u.kmh(a.speed)} />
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
