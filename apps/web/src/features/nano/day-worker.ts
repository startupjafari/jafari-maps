import { planVisits, type Trip } from './day-order';

/** Many places take a fifth of a second: the camera must not wait for that. */
addEventListener('message', (e: MessageEvent<Trip>) => postMessage(planVisits(e.data)));
