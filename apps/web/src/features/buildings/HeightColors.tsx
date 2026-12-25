import { useLang } from '../../i18n';
import { buildingsDict } from '../../i18n/buildings';
import { useFormat } from '../../lib/format';
import { settings, useSettings, useTheme } from '../../lib/settings';
import { ToggleTile } from '../ToggleTile';
import { heightColors } from './facts';

export function HeightTile() {
  const b = buildingsDict[useLang()];
  const on = useSettings((s) => s.heights);
  const shown = useSettings((s) => s.groups.buildings);
  return <ToggleTile label={b.colors} hint={shown ? b.colorsHint : b.hidden} checked={on && shown} disabled={!shown} onChange={(heights) => settings.set({ heights })} />;
}

export function HeightLegend() {
  const b = buildingsDict[useLang()];
  const f = useFormat();
  const { steps, unknown } = heightColors(useTheme());
  const on = useSettings((s) => s.heights && s.groups.buildings);
  if (!on) return null;
  return (
    <div className="stack stack--tight">
      <h4>{b.legend}</h4>
      <ul className="legend legend--columns">
        {steps.map((s, i) => (
          <li key={s.from}>
            <i style={{ background: s.color }} aria-hidden />
            {steps[i + 1] ? b.between(f.number(s.from), f.number(steps[i + 1]!.from)) : b.from(f.number(s.from))}
          </li>
        ))}
        <li>
          <i style={{ background: unknown }} aria-hidden />
          {b.noData}
        </li>
      </ul>
      <p className="muted small">{b.about}</p>
    </div>
  );
}
