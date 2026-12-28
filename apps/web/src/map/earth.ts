import type { Camera } from '@jafari/maps';

/** Where the whole Earth is looked at first: its disc takes the same part of any window, `side` is the shorter one of it, px. */
export const earthAt = (side: number): Camera => ({ center: [74.289, 29.488], zoom: Math.max(0, 2.51 + Math.log2(Math.max(side, 1) / 959)), bearing: 0, pitch: 0 });
