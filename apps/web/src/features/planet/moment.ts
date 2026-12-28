import { useSyncExternalStore } from 'react';
import { nav, useNav } from '../../lib/nav';
import { type Sky, skyOf, useBody } from './body';

const MINUTE = 60_000;
/** The clock of the page, once a minute: the Sun moves half a degree an hour there. */
const useClock = () =>
  useSyncExternalStore(
    (f) => {
      const timer = setInterval(f, 20_000);
      return () => clearInterval(timer);
    },
    () => Math.floor(Date.now() / MINUTE) * MINUTE,
  );
/** For which moment the sky is. With even light it is the present one. */
export function useMoment(): number {
  const time = useNav((n) => n.time);
  const now = useClock();
  return typeof time === 'number' ? time : now;
}
export function useSky(): Sky {
  const { sky } = useBody();
  return skyOf(sky.data, useMoment());
}
export const momentNow = () => {
  const { time } = nav.get();
  return typeof time === 'number' ? time : Date.now();
};
