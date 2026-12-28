import type { LngLat } from '@jafari/maps';
import { useEffect, useMemo, useRef } from 'react';
import { useMap } from '../../map/controller';
import { finder } from './profile';

/** How far from the line the mouse still points at it, CSS pixels. */
const REACH = 14;

/** Tells which share of the way (0…1) the mouse points at on the map, and `null` once it has left the line.
 *  Not for fingers: they move the map. */
export function usePointed(line: LngLat[], tell: (share: number | null) => void) {
  const map = useMap();
  const find = useMemo(() => finder(line), [line]);
  const on = useRef(false);
  useEffect(() => {
    const box = document.getElementById('map');
    if (!map || !box || line.length < 2) return;
    let frame = 0;
    const leave = () => {
      cancelAnimationFrame(frame);
      // A sample picked on the chart is not ours to put away.
      if (on.current) tell(null);
      on.current = false;
    };
    const move = (e: PointerEvent) => {
      if (e.pointerType !== 'mouse' || e.buttons) return leave();
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const r = box.getBoundingClientRect();
        const [x, y] = [e.clientX - r.left, e.clientY - r.top];
        const p = map.unproject([x, y]);
        // Beside the globe there is no place.
        if (!p.every(Number.isFinite)) return leave();
        const { share, position } = find(p);
        const [px, py] = map.project(position);
        if (!(Math.hypot(px - x, py - y) <= REACH)) return leave();
        on.current = true;
        tell(share);
      });
    };
    box.addEventListener('pointermove', move);
    box.addEventListener('pointerleave', leave);
    return () => {
      cancelAnimationFrame(frame);
      box.removeEventListener('pointermove', move);
      box.removeEventListener('pointerleave', leave);
    };
  }, [map, line, find, tell]);
}
