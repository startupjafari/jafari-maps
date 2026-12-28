import type { Camera, LngLat, Shot } from '@jafari/maps';
import { metresPerPixel } from '../../lib/geo';

/** Degrees from the north. */
export type Side = 0 | 90 | 180 | 270;
export type Move =
  | { to: 'closer' | 'farther' | 'top' | 'tilt' | 'around' | 'world' }
  /** Around itself: by an angle, or to a side of the world. */
  | { to: 'turn'; by?: number; side?: Side }
  /** Along the ground: to a side of the world or of the screen. */
  | { to: 'shift'; side: Side; screen?: boolean };

/** From here the whole planet is seen; farther there is only the dark. */
export const WHOLE = 1.7;
const NEAREST = 18;
const EARTH = 111_320;

const short = (a: number) => ((((a + 180) % 360) + 360) % 360) - 180;

/** One unbroken movement for all that was asked. `far` is how much of it: 1 is the usual. `null`: it stands there already. */
export function moveShots(c: Camera, moves: readonly Move[], far: number, width: number, height: number, still: boolean): Shot[] | null {
  let [center, zoom, bearing, pitch]: [LngLat, number, number, number] = [c.center, c.zoom, c.bearing, c.pitch];
  let orbit = 0;
  for (const m of moves) {
    if (m.to === 'closer') zoom = Math.max(zoom, Math.min(NEAREST, zoom + 1.5 * far));
    else if (m.to === 'farther') zoom = Math.min(zoom, Math.max(WHOLE, zoom - 1.5 * far));
    else if (m.to === 'world') [zoom, pitch, bearing] = [WHOLE, 0, 0];
    else if (m.to === 'top') pitch = 0;
    else if (m.to === 'tilt') pitch = 60;
    else if (m.to === 'around') orbit = 360;
    else if (m.to === 'turn') bearing += m.side === undefined ? (m.by ?? 60) * (Math.abs(m.by ?? 0) === 180 ? 1 : far) : short(m.side - bearing);
    else if (m.to === 'shift') {
      const angle = ((m.side + (m.screen ? bearing : 0)) * Math.PI) / 180;
      const cos = Math.max(0.1, Math.cos((center[1] * Math.PI) / 180));
      const way = Math.min(3_000_000, metresPerPixel(center[1], zoom) * Math.min(width, height) * 0.45 * far);
      const lat = Math.max(-82, Math.min(82, center[1] + (way * Math.cos(angle)) / EARTH));
      center = [center[0] + (way * Math.sin(angle)) / EARTH / cos, lat];
    }
  }
  if (orbit) pitch = Math.max(45, pitch);
  const stands = Math.abs(zoom - c.zoom) < 0.05 && bearing === c.bearing && Math.abs(pitch - c.pitch) < 1 && center === c.center;
  if (stands && !orbit) return null;
  // With less motion a full turn would end where it began: another side is shown at once.
  if (orbit && still) return [{ center, zoom, pitch, bearing: bearing + 120, ms: 0 }];
  return [{ center, zoom, pitch, bearing, ms: stands ? 0 : 1400, ...(orbit && { orbit, hold: 24_000 }) }];
}
