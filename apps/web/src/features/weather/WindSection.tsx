import { WIND_SCALE } from '@jafari/maps';
import { useLang } from '../../i18n';
import { weatherDict } from '../../i18n/weather';
import type { CatalogLayer } from '../../lib/catalog';
import { useSettings } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { ToggleTile } from '../ToggleTile';
import { setWindOn, useWindOn, windLayer, windState } from './wind';

const still = matchMedia('(prefers-reduced-motion: reduce)');
/** Of the arrow in the legend, metres a second. */
const SAMPLE = 10;

export function WindSection({ layer, layers }: { layer: CatalogLayer; layers: readonly CatalogLayer[] }) {
  const c = weatherDict[useLang()].particles;
  const on = useWindOn();
  const { is } = useStore(windState, (s) => s);
  const arrows = useSettings((s) => s.profile === 'performance') || still.matches;
  const some = !!windLayer(layers, layer);
  return (
    <div className="stack stack--tight">
      <ToggleTile label={c.show} hint={some ? (arrows ? c.arrows : c.moving) : undefined} checked={on && some} disabled={!some} onChange={setWindOn} />
      {!some && <p className="muted small">{c.noField}</p>}
      {some && on && (
        <div role="status" className="stack stack--tight">
          {is === 'loading' && <p className="muted small">{c.loading}</p>}
          {is === 'none' && <p className="muted small">{c.noTime}</p>}
          {is === 'outside' && <p className="muted small">{c.outside}</p>}
          {is === 'failed' && <p className="muted small">{c.failed}</p>}
          {is === 'shown' &&
            (arrows ? (
              <p className="wind-key small">
                <svg width={SAMPLE * WIND_SCALE.arrow + 2} height="12" viewBox={`0 0 ${SAMPLE * WIND_SCALE.arrow + 2} 12`} aria-hidden>
                  <path d={`M1 6H${SAMPLE * WIND_SCALE.arrow}M${SAMPLE * WIND_SCALE.arrow - 6} 1.5L${SAMPLE * WIND_SCALE.arrow} 6L${SAMPLE * WIND_SCALE.arrow - 6} 10.5`} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                </svg>
                {c.sample(SAMPLE)}
              </p>
            ) : (
              <p className="muted small">{c.about}</p>
            ))}
        </div>
      )}
    </div>
  );
}
