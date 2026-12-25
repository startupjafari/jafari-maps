import { Button, IconButton, State } from '@jafari/maps-ui';
import { Crosshair, SatelliteDish, Share2 } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { countryName } from '../../i18n/countries';
import { flyersDict } from '../../i18n/flyers';
import { num } from '../../i18n/plural';
import { shipsDict } from '../../i18n/ships';
import { exact, relative } from '../../lib/freshness';
import { formatCoords } from '../../lib/geo';
import { share } from '../../lib/share';
import { arrival, flagOf, kindOfShip, moves, shipName } from '../../lib/ships';
import { SourceLine, useNow } from '../layers/Fresh';
import { Sheet } from '../Sheet';
import { Loading, Now, Row, useFind, usePlace, useUnits } from './parts';
import { useSky } from './store';

export function OfShip({ id, onClose }: { id: string; onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const [c, words] = [shipsDict[lang], flyersDict[lang]];
  const u = useUnits();
  useNow();
  const { sea, noShips, knownShips } = useSky((s) => s);
  const s = knownShips.get(String(Number(id)));
  const place = usePlace(s ? { kind: 'ship', key: s.mmsi } : null);
  const find = useFind(id, place, (z) => Math.max(z, 11));
  const close = { id: `ship/${id}`, onClose };
  if (!s) {
    if (!sea && !noShips) return <Loading {...close} />;
    return <Sheet {...close} title={c.ships}><State icon={SatelliteDish} title={c.gone} text={c.goneText} /></Sheet>;
  }
  const flag = flagOf(s.mmsi);
  const course = moves(s) ? s.course : null;
  const eta = arrival(s.eta, s.time);
  const metres = (m: number) => num(lang, m, 1);
  return (
    <Sheet {...close} title={shipName(s)} heading={<p className="muted">{[c.kinds[kindOfShip(s.kind)], flag && countryName(flag, lang)].filter(Boolean).join(', ')}</p>} actions={<IconButton label={t.object.share} icon={Share2} onClick={() => void share(shipName(s))} />}>
      <Now all={[[c.speed, s.speed === null ? '—' : u.kmh(moves(s) ? s.speed : 0)], [c.course, course === null ? '—' : `${num(lang, course)}°, ${words.sides[Math.round(course / 45) % 8]}`]]} />
      <div className="pad actions">
        <Button variant="primary" icon={Crosshair} disabled={!place} onClick={find}>
          {words.find}
        </Button>
      </div>
      <dl className="facts">
        <Row label={c.status}>{s.status !== null && c.statuses[s.status]}</Row>
        <Row label={c.destination}>{s.destination}</Row>
        <Row label={c.eta}>{s.destination && eta !== null && exact(eta, lang)}</Row>
        <Row label={c.draught}>{s.draught !== null && <span className="jm-num">{u.with_(s.draught, 'm', 1)}</span>}</Row>
        <Row label={c.size}>{s.length !== null && s.width !== null && <span className="jm-num">{metres(s.length)} × {u.with_(s.width, 'm')}</span>}</Row>
        <Row label={c.place}><span className="jm-num">{formatCoords(place?.position ?? s.position, 3)}</span></Row>
        <Row label="IMO">{s.imo !== null && <span className="jm-num">{s.imo}</span>}</Row>
        <Row label="MMSI"><span className="jm-num">{id}</span></Row>
        <Row label={c.heardAt}>{relative(s.time * 1000, t, lang)}</Row>
      </dl>
      {(s.name || s.destination) && <p className="pad muted small">{c.typed}</p>}
      {!!sea?.sources.length && <div className="pad stack stack--tight">{sea.sources.map((x) => <SourceLine key={x.id} source={x} />)}</div>}
    </Sheet>
  );
}
