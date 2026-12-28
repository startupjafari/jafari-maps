import { Skeleton } from '@jafari/maps-ui';
import type { FlyerPlace, FlyerRef } from '@jafari/maps';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { flyersDict } from '../../i18n/flyers';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { framing, useMap } from '../../map/controller';
import { Sheet } from '../Sheet';
import { pressed } from './store';

/** What the cards of everything that moves have in common. */

/** Metres. */
const HIGH = 3_000_000;

/** Where it is, once a second. */
export function usePlace(ref: FlyerRef | null) {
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

export function useFind(id: string, place: FlyerPlace | null, zoom: (now: number) => number) {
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

export const Row = ({ label, children }: { label: string; children: ReactNode }) =>
  children ? (
    <div className="fact">
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  ) : null;

/** Two numbers that change while one looks. */
export function Now({ all }: { all: readonly (readonly [string, string])[] }) {
  const c = flyersDict[useLang()];
  return (
    <div className="sky-now" role="group" aria-label={c.now}>
      {all.map(([label, value]) => (
        <div key={label}>
          <span className="muted small">{label}</span>
          <strong className="jm-num">{value}</strong>
        </div>
      ))}
    </div>
  );
}

export function useUnits() {
  const lang = useLang();
  const with_ = (n: number, unit: string, digits = 0) => `${num(lang, n, digits).replace(/^-/, '\u2212')}\u00A0${unitName(unit, lang)}`;
  return {
    km: (m: number) => with_(m / 1000, 'km'),
    m: (m: number) => with_(Math.round(m / 10) * 10, 'm'),
    kmh: (ms: number) => with_(ms > 1000 ? Math.round((ms * 3.6) / 10) * 10 : ms * 3.6, 'km/h'),
    with_,
  };
}

export const Loading = ({ id, onClose }: { id: string; onClose(): void }) => {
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
