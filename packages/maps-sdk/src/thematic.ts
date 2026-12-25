import type { Engine } from './engine.js';
import { type FlatFlows, checkFlows, pushFlows } from './flows.js';
import { type FlatHeat, checkHeat, pushHeat } from './heat.js';
import { type FlatHexes, checkHexes, pushHexes } from './hexes.js';
import type { FlowOverlay, HeatOverlay, HexOverlay, Overlay } from './types.js';

/** Overlays that are effects of the engine. */
export type Thematic = FlatFlows | FlatHexes | FlatHeat;
type Source = FlowOverlay | HexOverlay | HeatOverlay;

export const isThematic = (o: Overlay): o is Source => o.type === 'flows' || o.type === 'hexes' || o.type === 'heat';

export function checkThematic(o: Source): Thematic {
  return o.type === 'flows' ? checkFlows(o) : o.type === 'hexes' ? checkHexes(o) : checkHeat(o);
}

export function pushThematic(e: Engine, id: string, o: Thematic): void {
  if (o.type === 'flows') pushFlows(e, id, o);
  else if (o.type === 'hexes') pushHexes(e, id, o);
  else pushHeat(e, id, o);
}
