import type { LngLat } from '@jafari/maps';
import { useEffect } from 'react';
import { useNav } from '../../lib/nav';
import { useShown, isData } from './body';
import { phaseOf } from './geo';
import { useSky } from './moment';
import { able, useBodyMap } from './sdk';

const EARTH_KM = 6371;

/** Lights the ground from where the Sun is, unless its colours stand for numbers: at night they would say something else. */
export const useSunShines = () => {
  const off = useNav((n) => n.time === 'off');
  const data = useShown().some((s) => isData(s.layer) && s.opacity > 0);
  return { shines: !off && !data, data };
};

export function SunOnBody() {
  const map = useBodyMap();
  const { sun, earth, at } = useSky();
  const { shines } = useSunShines();
  const key = shines && sun ? JSON.stringify([sun, earth?.position, +at]) : null;
  useEffect(() => {
    const [subsolar, under, time] = key ? JSON.parse(key) : [null, null, 0];
    able(map, 'setSunVector')?.(subsolar ? { subsolar, ...(under ? { earth: under } : {}), time: new Date(time) } : null);
    able(map, 'setReliefShadows')?.(!!subsolar);
  }, [map, key]);
  // The stars turn with the time given above, so they come with the call that takes it.
  useEffect(() => {
    if (able(map, 'setSunVector')) map?.setAtmosphere({ stars: true });
  }, [map]);
  // The Earth hangs in the sky whatever the light is: how large, how full and over which place.
  const hung = earth?.km ? JSON.stringify([earth.position, earth.km, sun ? 1 - phaseOf(sun, earth.position).lit : 1]) : null;
  useEffect(() => {
    if (!hung) return void able(map, 'setBodyInSky')?.(null);
    const [subpoint, km, phase] = JSON.parse(hung) as [LngLat, number, number];
    able(map, 'setBodyInSky')?.({ id: 'earth', subpoint, angularSize: (2 * Math.asin(EARTH_KM / km) * 180) / Math.PI, phase, distance: km * 1000 });
  }, [map, hung]);
  return null;
}
