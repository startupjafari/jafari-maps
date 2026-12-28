import type { LngLat, Overlay } from '@jafari/maps';
import { useMemo } from 'react';
import { type PinSpec, useOverlay, usePins } from '../../map/controller';

export interface Mark {
  at: LngLat;
  name: string;
  /** Its number in the list; without one it is a dot. */
  text?: string;
  run(): void;
}

/** What an answer tells of, on the map and with the numbers of its rows. */
export default function NearView({ marks, from, label, ring, line }: { marks: readonly Mark[]; from: LngLat | null; label: string; ring?: readonly LngLat[]; line?: readonly LngLat[] }) {
  const pins = useMemo(
    (): PinSpec[] => [
      ...(from ? [{ key: 'near-from', position: from, label, kind: 'dot', color: '#f59f00', active: true } satisfies PinSpec] : []),
      // The first lies over the others.
      ...marks.map((m, i): PinSpec => ({ key: `near-${i}`, position: m.at, label: m.text ? `${m.text}. ${m.name}` : m.name, kind: m.text ? 'pin' : 'dot', text: m.text, onClick: m.run })).reverse(),
    ],
    [marks, from, label],
  );
  usePins(pins);
  const shape = useMemo((): Overlay | null => {
    const c = ring?.length ? [...ring, ring[0]!] : line ? [...line] : null;
    return c && { type: 'line', coordinates: c, color: '#6ca8ff', width: ring ? 3 : 7, order: 21, outline: { color: '#0b1730', width: 2 } };
  }, [ring, line]);
  useOverlay('nano-near', shape);
  return null;
}
