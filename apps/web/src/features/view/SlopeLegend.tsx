import { SLOPE_CLASSES } from '@jafari/maps';
import { useLang } from '../../i18n';
import { viewDict } from '../../i18n/view';
import { useFormat } from '../../lib/format';
import { useTheme } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { cameraStore } from '../../map/controller';

/** The map draws them from here on (docs/MAP_ENGINE.md). */
const SEEN = 7.5;

export function SlopeLegend() {
  const v = viewDict[useLang()];
  const f = useFormat();
  const steps = SLOPE_CLASSES[useTheme()];
  const far = useStore(cameraStore, (c) => c.zoom < SEEN);
  return (
    <div className="stack stack--tight">
      <h4>{v.slopesLegend}</h4>
      <ul className="legend legend--columns">
        {steps.map((s, i) => (
          <li key={s.from}>
            <i style={{ background: s.color }} aria-hidden />
            {steps[i + 1] ? `${f.number(s.from)}–${f.number(steps[i + 1]!.from)}°` : v.slopeFrom(f.number(s.from))}
          </li>
        ))}
      </ul>
      {far && <p className="small">{v.slopesFar}</p>}
      <p className="muted small">{v.slopesAbout}</p>
    </div>
  );
}
