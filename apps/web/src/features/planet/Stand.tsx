import type { LngLat } from '@jafari/maps';
import { Button } from '@jafari/maps-ui';
import { Earth, Orbit, Plane } from 'lucide-react';
import { isPhone } from '../../lib/media';
import { go } from '../../lib/nav';
import { cameraStore } from '../../map/controller';
import { useBody, useWords } from './body';
import { skyAt, towards } from './geo';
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

/** From the ground, towards the Earth. Where it never rises there is nothing to turn to. */
export function LookAtEarth({ at }: { at: LngLat }) {
  const c = useWords();
  const map = useBodyMap();
  const { radius } = useBody();
  const { earth } = useSky();
  if (!able(map, 'setBodyInSky') || !earth?.km) return null;
  const seen = skyAt(at, earth.position, (earth.km * 1000) / radius);
  const look = () => (clear(), map!.flyTo({ center: at, zoom: 14, pitch: 85, bearing: seen.azimuth }));
  return (
    <Button icon={Earth} disabled={seen.elevation <= 0} onClick={look} data-tip={seen.elevation <= 0 ? c.sky.hidden : undefined}>
      {c.fly.earth}
    </Button>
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
