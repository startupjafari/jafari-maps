import { useMemo } from 'react';
import { go } from '../../lib/nav';
import { type PinSpec, useOverlay, usePins } from '../../map/controller';
import { restOf, useFlowChoice } from '../analytics/flows';
import { isShown, overlaysOf, useLayers, type UserLayer } from './layers';
import { colorOf, usePlaces } from './store';

/** Layers and favourites on the map, whatever sheet is open. */
export function PlacesOnMap({ quiet }: { quiet: boolean }) {
  const items = usePlaces((s) => s.items);
  const state = useLayers((s) => s);
  usePins(
    useMemo(
      (): PinSpec[] =>
        quiet
          ? []
          : (items ?? []).slice(0, 500).map((p) => ({
              key: p.id,
              position: p.position,
              label: p.name,
              kind: 'place',
              color: colorOf(p.color),
              onClick: () => go({ panel: 'here', here: p.position }),
            })),
      [items, quiet],
    ),
  );
  return state.items?.map((l) => isShown(state, l.id) && l.data && <LayerOnMap key={l.id} layer={l} />);
}
function LayerOnMap({ layer }: { layer: UserLayer }) {
  const { layer: flowing, key } = useFlowChoice();
  const flow = flowing === layer.id ? key : null;
  const o = useMemo(() => overlaysOf(flow && layer.data ? { ...layer, data: restOf(layer.data, flow) } : layer), [layer, flow]);
  useOverlay(`layer-${layer.id}-fill`, o.fill);
  useOverlay(`layer-${layer.id}-line`, o.line);
  useOverlay(`layer-${layer.id}-points`, o.points);
  return null;
}
