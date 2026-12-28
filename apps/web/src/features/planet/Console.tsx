import { IconButton, Mark } from '@jafari/maps-ui';
import { Info, Layers, type LucideIcon, Minus, Navigation2, Plus, Rocket, Ruler, SunMoon, View } from 'lucide-react';
import type { CSSProperties } from 'react';
import { useLang, useT } from '../../i18n';
import { num } from '../../i18n/plural';
import { useFormat } from '../../lib/format';
import { useNarrow, usePhone } from '../../lib/media';
import { go, type Panel, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore, useMap } from '../../map/controller';
import { BodySwitch } from '../console/BodySwitch';
import { Quick } from '../console/Quick';
import { useBody, useWords } from './body';
import { distance, metresPerPixel } from './geo';
import { SearchField } from './SearchField';
import { usePlace } from './words';

const MODES = [
  { id: 'view', icon: View },
  { id: 'layers', icon: Layers },
  { id: 'missions', icon: Rocket },
  { id: 'time', icon: SunMoon },
  { id: 'measure', icon: Ruler },
  { id: 'about', icon: Info },
] as const satisfies readonly { id: Panel; icon: LucideIcon }[];

/** The same islands as on the Earth, with the tools of a body. */
export function BodyConsole() {
  const t = useT();
  const c = useWords();
  const panel = useNav((n) => n.panel);
  const phone = usePhone();
  const narrow = useNarrow();
  const { missions } = useBody();
  return (
    <footer className="console">
      <div className="tools">
        <span className="console__mark">
          <Mark size={28} />
          <span className="jm-sr">{t.app.name}</span>
        </span>
        <nav className="modes" aria-label={t.modes.label}>
          {!narrow && <BodySwitch tool />}
          {MODES.filter((m) => m.id !== 'missions' || missions).map(({ id, icon: Icon }) => (
            <button key={id} type="button" id={`mode-${id}`} className="mode" aria-expanded={panel === id} aria-controls={panel === id ? 'sheet' : undefined} onClick={() => go({ panel: panel === id ? null : id })}>
              <Icon size={20} aria-hidden />
              <span>{c.modes[id]}</span>
            </button>
          ))}
        </nav>
        {!phone && <Quick />}
      </div>
      <SearchField />
    </footer>
  );
}

export function BodyControls() {
  const t = useT();
  const map = useMap();
  const phone = usePhone();
  const narrow = useNarrow();
  return (
    <div className="controls" data-tips="beside">
      {!phone && (
        <div className="controls__group">
          <IconButton label={t.map.zoomIn} icon={Plus} disabled={!map} onClick={() => map?.easeTo({ zoom: map.camera().zoom + 1 }, 200)} />
          <Zoom />
          <IconButton label={t.map.zoomOut} icon={Minus} disabled={!map} onClick={() => map?.easeTo({ zoom: map.camera().zoom - 1 }, 200)} />
        </div>
      )}
      <Compass bare={phone} />
      {narrow && (
        <div className="controls__group controls__modes">
          <BodySwitch />
        </div>
      )}
    </div>
  );
}

function Zoom() {
  const t = useT();
  const lang = useLang();
  const zoom = useStore(cameraStore, (c) => c.zoom.toFixed(1));
  return (
    <span className="zoom jm-num" data-tip={t.map.zoom}>
      <span className="jm-sr">{t.map.zoom} </span>
      {num(lang, Number(zoom), 1, 1)}
    </span>
  );
}

function Compass({ bare }: { bare: boolean }) {
  const t = useT();
  const map = useMap();
  const pose = useStore(cameraStore, (c) => `${Math.round(c.bearing)} ${Math.round(c.pitch)}`);
  const [bearing, pitch] = pose.split(' ').map(Number) as [number, number];
  const level = bearing % 360 === 0 && pitch === 0;
  if (bare && level) return null;
  return (
    <div className="controls__group">
      <IconButton label={t.map.north} icon={Navigation2} disabled={!map || level} className="compass" style={{ '--turn': `${-bearing}deg` } as CSSProperties} onClick={() => map?.easeTo({ bearing: 0, pitch: 0 }, 300)} />
    </div>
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
    const mpp = metres > 0 ? metres : metresPerPixel(c.center[1], c.zoom, radius);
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
