import { Info, Layers, type LucideIcon, Rocket, Ruler, SunMoon, View } from 'lucide-react';
import { createPortal } from 'react-dom';
import { useT } from '../../i18n';
import { usePlace } from '../../lib/place';
import { useFormat } from '../../lib/format';
import { go, type Panel, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore, useMap } from '../../map/controller';
import { toolSlot } from '../console/Console';
import { useBody, useWords } from './body';
import { distance, metresPerPixel } from './geo';

const MODES = [
  { id: 'view', icon: View },
  { id: 'layers', icon: Layers },
  { id: 'missions', icon: Rocket },
  { id: 'time', icon: SunMoon },
  { id: 'measure', icon: Ruler },
  { id: 'about', icon: Info },
] as const satisfies readonly { id: Panel; icon: LucideIcon }[];

/** The tools of a body in the island where those of the Earth are. */
export function BodyModes() {
  const c = useWords();
  const slot = useStore(toolSlot, (s) => s.element);
  const panel = useNav((n) => n.panel);
  const { missions } = useBody();
  return (
    slot &&
    createPortal(
      MODES.filter((m) => m.id !== 'missions' || missions).map(({ id, icon: Icon }) => (
        <button key={id} type="button" id={`mode-${id}`} className="mode" aria-expanded={panel === id} aria-controls={panel === id ? 'sheet' : undefined} onClick={() => go({ panel: panel === id ? null : id })}>
          <Icon size={20} aria-hidden />
          <span>{c.modes[id]}</span>
        </button>
      )),
      slot,
    )
  );
}

export function BodyPosition() {
  const t = useT();
  const place = usePlace();
  const text = useStore(cameraStore, (c) => place(c.center, c.zoom > 10 ? 4 : c.zoom > 6 ? 3 : 2));
  return (
    <span className="position jm-num" data-tip={t.map.coords}>
      <span className="jm-sr">{t.map.coords} </span>
      {text}
    </span>
  );
}

const MOST = 96;
/** Measured on the map itself: near a pole the zoom belongs to another frame, and the camera does not say to which. */
export function BodyScale() {
  const t = useT();
  const f = useFormat();
  const map = useMap();
  const { radius } = useBody();
  const key = useStore(cameraStore, (c) => {
    const box = document.getElementById('map');
    const [x, y] = [(box?.clientWidth ?? 0) / 2, (box?.clientHeight ?? 0) / 2];
    const [a, b] = map ? [map.unproject([x - 8, y]), map.unproject([x + 8, y])] : [];
    const metres = a && b && [...a, ...b].every(Number.isFinite) ? distance(a, b, radius) / 16 : 0;
    const mpp = metres > 0 ? metres : metresPerPixel(c.zoom, radius);
    const pow = 10 ** Math.floor(Math.log10(mpp * MOST));
    const long = ([5, 2, 1].find((k) => k * pow <= mpp * MOST) ?? 1) * pow;
    return `${long} ${Math.round(long / mpp)}`;
  });
  const [metres, px] = key.split(' ').map(Number) as [number, number];
  const label = metres >= 1000 ? f.distance(metres) : `${metres}\u00A0${t.units.m}`;
  return (
    <div className="scale" role="img" aria-label={t.map.scale(label)}>
      <span className="jm-num">{label}</span>
      <i style={{ width: px }} />
    </div>
  );
}
