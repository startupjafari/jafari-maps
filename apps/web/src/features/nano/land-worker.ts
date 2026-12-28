import { type Job, work } from './land-jobs';
import type { Grid } from './land-math';

/** Half a million rays or a way over a quarter of a million cells: the map goes on moving meanwhile. */
addEventListener('message', (e: MessageEvent<{ grid: Grid; job: Job }>) => postMessage(work(e.data.grid, e.data.job)));
