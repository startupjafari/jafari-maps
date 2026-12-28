import { useEffect } from 'react';
import { useNav } from '../../lib/nav';
import { isData, type Sky, useShown } from './body';
import { useSky } from './moment';
import { able, useBodyMap } from './sdk';
import { hang, light } from './world';

/** Lights the ground from where the Sun is, unless its colours stand for numbers: at night they would say something else. */
export const useSunShines = () => {
  const off = useNav((n) => n.time === 'off');
  const data = useShown().some((s) => isData(s.layer) && s.opacity > 0);
  return { shines: !off && !data, data };
};

export function SunOnBody() {
  const map = useBodyMap();
  const sky = useSky();
  const { shines } = useSunShines();
  const key = JSON.stringify(sky);
  useEffect(() => light(map, shines ? (JSON.parse(key) as Sky) : null), [map, shines, key]);
  // The stars turn with the time given above, so they come with the call that takes it.
  useEffect(() => {
    if (able(map, 'setSunVector')) map?.setAtmosphere({ stars: true });
  }, [map]);
  // The Earth hangs in the sky whatever the light is.
  useEffect(() => hang(map, JSON.parse(key) as Sky), [map, key]);
  return null;
}
