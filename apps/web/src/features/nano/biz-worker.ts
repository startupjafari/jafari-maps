import { type BizJob, workBiz } from './biz-math';

/** Hundreds of branches over tens of thousands of cells: the map goes on moving meanwhile. */
addEventListener('message', (e: MessageEvent<BizJob>) => postMessage(workBiz(e.data)));
