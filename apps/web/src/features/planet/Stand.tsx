import type { LngLat } from '@jafari/maps';
import { Button } from '@jafari/maps-ui';
import { Earth, Orbit, Plane } from 'lucide-react';
import { useLang } from '../../i18n';
import { num } from '../../i18n/plural';
import { useFormat } from '../../lib/format';
import { isPhone } from '../../lib/media';
import { go } from '../../lib/nav';
import { cameraStore } from '../../map/controller';
import { useBody, useWords } from './body';
import { distance, skyAt, towards } from './geo';
import { useSky } from './moment';
import { able, useBodyMap } from './sdk';

/** A sheet covers the middle of a phone, where the flight goes. "Back" returns to it. */
const clear = () => isPhone() && go({ panel: null });

/** Comes down to the place in one long move and goes once around it. */
export function FlyThere({ at, zoom }: { at: LngLat; zoom: number }) {
  const c = useWords();
  const map = useBodyMap();
  const fly = () => (clear(), map?.play([{ center: at, zoom, pitch: 60, bearing: map.camera().bearing }, { orbit: 360, hold: 24_000 }]));
  return (
    <Button icon={Orbit} disabled={!map} onClick={fly}>
      {c.fly.there}
    </Button>
  );
}

/** How far a flight goes and how high over the ground, metres. */
const [FAR, HIGH, STEPS] = [400_000, 12_000, 40];
/** Over the surface, the way the map looks now. */
export function FlyOver({ at }: { at?: LngLat }) {
  const c = useWords();
  const map = useBodyMap();
  const { radius } = useBody();
  const flight = able(map, 'flight');
  if (!flight) return null;
  const fly = () => {
    clear();
    const { center, bearing } = cameraStore.get();
    flight(Array.from({ length: STEPS + 1 }, (_, i) => ({ position: towards(at ?? center, bearing, (FAR * i) / STEPS, radius), altitude: HIGH })));
  };
  return (
    <Button icon={Plane} onClick={fly}>
      {c.fly.over}
    </Button>
  );
}

/** The window reaches about 13° over the horizon, and its upper edge is under the islands: higher than this the Earth is not in it, degrees. */
const TOP = 9;
/** Where it stands well over the mountains and is seen whole. */
const LOW = 6;
/** The nearest place where the Earth is so low: straight away from the point that has it overhead. */
function lower(at: LngLat, under: LngLat, far: number): LngLat {
  const { azimuth } = skyAt(at, under, far);
  let [a, b] = [0, Math.PI];
  for (let i = 0; i < 40; i++) {
    const m = (a + b) / 2;
    if (skyAt(towards(at, azimuth + 180, m, 1), under, far).elevation > LOW) a = m;
    else b = m;
  }
  return towards(at, azimuth + 180, a, 1);
}

/** From the ground, towards the Earth. Where it never rises there is nothing to turn to, and from under it one goes to where it is low. */
export function LookAtEarth({ at }: { at: LngLat }) {
  const c = useWords();
  const lang = useLang();
  const f = useFormat();
  const map = useBodyMap();
  const { radius } = useBody();
  const { earth } = useSky();
  if (!able(map, 'setBodyInSky') || !earth?.km) return null;
  const far = (earth.km * 1000) / radius;
  const seen = skyAt(at, earth.position, far);
  const down = seen.elevation <= 0;
  const from = seen.elevation > TOP ? lower(at, earth.position, far) : at;
  const away = from === at ? 0 : distance(at, from, radius);
  const look = () => (clear(), map!.flyTo({ center: from, zoom: 14, pitch: 85, bearing: skyAt(from, earth.position, far).azimuth }));
  return (
    <>
      <Button icon={Earth} disabled={down} onClick={look}>
        {c.fly.earth}
      </Button>
      {(down || away > 0) && <p className="stand__note muted small">{down ? c.fly.down : c.fly.high(num(lang, seen.elevation), f.distance(away), num(lang, LOW))}</p>}
    </>
  );
}

export function StandHere({ at }: { at: LngLat }) {
  return (
    <div className="pad actions actions--few">
      <FlyThere at={at} zoom={9} />
      <LookAtEarth at={at} />
      <FlyOver at={at} />
    </div>
  );
}
