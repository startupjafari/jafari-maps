import { nav } from '../../lib/nav';
import { type BodyLayer, type BodyInfo } from './api';
import { MOST_LAYERS, putBase, setAll } from './store';

/** A look of the whole ground: a picture of it, or its heights in colours so thick that nothing shows through. */
export type LookKind = 'picture' | 'relief';
export interface Look {
  id: string;
  kind: LookKind;
  layer: BodyLayer;
}
type Chosen = Readonly<Record<string, number | null>>;

/** Only what the set has of the whole body: bases, and the heights. */
export const looksOf = (layers: BodyInfo['layers']): Look[] => [
  ...layers.filter((l) => l.base).map((layer): Look => ({ id: layer.id, kind: 'picture', layer })),
  ...layers.filter((l) => !l.base && l.group === 'relief' && l.coverage === 'global').map((layer): Look => ({ id: layer.id, kind: 'relief', layer })),
];
/** Heights that let the picture through are a layer over it, not a look. */
export function lookNow(looks: readonly Look[], chosen: Chosen): Look | undefined {
  const pictures = looks.filter((l) => l.kind === 'picture');
  return looks.find((l) => l.kind === 'relief' && chosen[l.id] === 100) ?? pictures.find((l) => l.id in chosen) ?? pictures[0];
}
/** Is there room for one more over the picture? */
export const roomFor = (id: string, layers: BodyInfo['layers'], chosen: Chosen) => id in chosen || layers.filter((l) => !l.base && l.id in chosen).length < MOST_LAYERS;
export function putLook(look: Look, layers: BodyInfo['layers']): boolean {
  const chosen = nav.get().bodyLayers;
  if (look.kind === 'relief' && !roomFor(look.id, layers, chosen)) return false;
  const thick = new Set(looksOf(layers).filter((l) => l.kind === 'relief' && chosen[l.id] === 100).map((l) => l.id));
  const rest = Object.fromEntries(Object.entries(chosen).filter(([id]) => id !== look.id && !thick.has(id)));
  // Below all that lies over the ground.
  if (look.kind === 'relief') setAll({ [look.id]: 100, ...rest });
  else {
    setAll(rest);
    putBase(look.layer, layers);
  }
  return true;
}
