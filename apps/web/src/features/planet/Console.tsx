import { IconButton } from '@jafari/maps-ui';
import { ChartColumn, CloudSun, type LucideIcon } from 'lucide-react';
import { createPortal } from 'react-dom';
import { useLang, useT } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { weatherDict } from '../../i18n/weather';
import { usePhone } from '../../lib/media';
import { usePlace } from '../../lib/place';
import { useFormat } from '../../lib/format';
import { go, type Panel, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore, useMap } from '../../map/controller';
import { useStyleFlyout } from '../view/StyleFlyout';
import { Controls, Mode, MODES, NanoButton, toolSlot } from '../console/Console';
import { useBody } from './body';
import { BodyLooks } from './BodyLooks';
import { distance, metresPerPixel } from './geo';

/** The tools of the Earth in the same island and order. There are no roads and no addresses to build a route from. */
const TOOLS = MODES.filter((m) => m.id !== 'route');
export function BodyModes() {
  const slot = useStore(toolSlot, (s) => s.element);
  const panel = useNav((n) => n.panel);
  return slot && createPortal(TOOLS.map(({ id, icon }) => <Mode key={id} id={id} icon={icon} open={panel === id || (id === 'layers' && panel === 'missions')} />), slot);
}

/** The look, the weather and the numbers, where the Earth has them. */
export function BodyControls() {
  const styles = useStyleFlyout(<BodyLooks />);
  const phone = usePhone();
  const lang = useLang();
  return (
    <Controls>
      <div className="controls__group controls__modes">
        {phone && <NanoButton />}
        {styles.button}
        <Opens panel="weather" icon={CloudSun} label={weatherDict[lang].title} />
        <Opens panel="analytics" icon={ChartColumn} label={analyticsDict[lang].title} />
      </div>
      {styles.column}
    </Controls>
  );
}
function Opens({ panel, icon, label }: { panel: Panel; icon: LucideIcon; label: string }) {
  const map = useMap();
  const open = useNav((n) => n.panel === panel);
  return <IconButton id={`mode-${panel}`} label={label} icon={icon} disabled={!map} aria-pressed={open} aria-expanded={open} aria-controls={open ? 'sheet' : undefined} onClick={() => go({ panel: open ? null : panel })} />;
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
