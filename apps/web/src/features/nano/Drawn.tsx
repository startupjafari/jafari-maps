import type { Overlay } from '@jafari/maps';
import { useOverlay } from '../../map/controller';
import './risk.css';

/** What a colour on the map means. */
export interface Key {
  color: string;
  name: string;
}
/** Up to five layers of an answer on the map, there as long as the answer is, and their key. */
export default function Drawn({ shapes, keys = [] }: { shapes: readonly Overlay[]; keys?: readonly Key[] }) {
  useOverlay('nano-drawn-0', shapes[0] ?? null);
  useOverlay('nano-drawn-1', shapes[1] ?? null);
  useOverlay('nano-drawn-2', shapes[2] ?? null);
  useOverlay('nano-drawn-3', shapes[3] ?? null);
  useOverlay('nano-drawn-4', shapes[4] ?? null);
  if (!keys.length) return null;
  return (
    <ul className="risk-keys">
      {keys.map((k) => (
        <li key={k.name}>
          <i aria-hidden style={{ background: k.color }} />
          {k.name}
        </li>
      ))}
    </ul>
  );
}
