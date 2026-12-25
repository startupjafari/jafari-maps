import type { Language } from '@jafari/maps';
import { useMemo } from 'react';
import { useLang } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { useTheme } from '../../lib/settings';
import { classAt, FLAT, RAMPS, scaleOf } from './model';
import type { Shown } from './store';
import { bound, ranges, unitOf, valued } from './words';
import './analytics.css';

/** As pale as on the map. */
const paint = (color: string, look: Shown['look']) => ({ background: `color-mix(in srgb, ${color} ${look === 'columns' ? 100 : FLAT * 100}%, var(--jf-surface))` });

export function useScale(shown: Shown | null) {
  const theme = useTheme();
  return useMemo(() => shown && scaleOf(shown.data.values, theme), [shown, theme]);
}

/** Heat is relative to the window: numbers under its colours would be a lie. */
export function HeatKey() {
  const c = analyticsDict[useLang()];
  const ramp = RAMPS[useTheme()];
  return (
    <div className="heat-key">
      <span>{c.less}</span>
      <i style={{ background: `linear-gradient(to right, transparent, ${ramp.join(', ')})` }} aria-hidden />
      <span>{c.more}</span>
    </div>
  );
}

/** The steps stand close together: large ones are short, the list for the screen reader has them whole. */
const step = (lang: Language, v: number) => (v < 100_000 ? bound(lang, v, 2) : new Intl.NumberFormat(lang, { notation: 'compact', maximumSignificantDigits: 2 }).format(v));

/** The colours in a row, for the island on the map. */
export function Strip({ shown }: { shown: Shown }) {
  const lang = useLang();
  const c = analyticsDict[lang];
  const scale = useScale(shown);
  if (shown.look === 'heat') return <HeatKey />;
  if (!scale) return null;
  const { unit } = shown.data;
  return (
    <div className="color-scale">
      <p className="color-scale__title muted">{unitOf(c, unit)}</p>
      <div className="color-scale__steps" aria-hidden>
        {scale.from.map((v, i) => (
          <span key={v}>
            <i style={paint(scale.colors[i]!, shown.look)} />
            <b className="jm-num">{i === 0 && v > 0 && v < 0.01 && scale.from.length > 1 ? `<${bound(lang, scale.from[1]!, 2)}` : step(lang, v)}</b>
          </span>
        ))}
      </div>
      <p className="muted small">{c.most(valued(lang, unit, scale.max))}</p>
      <ul className="jm-sr" aria-label={unitOf(c, unit)}>
        {ranges(lang, unit, scale.from, scale.max).map((r) => (
          <li key={r}>{r}</li>
        ))}
      </ul>
    </div>
  );
}

/** Every class with its bounds and with how many cells there are. */
export function Classes({ shown }: { shown: Shown }) {
  const lang = useLang();
  const c = analyticsDict[lang];
  const scale = useScale(shown);
  if (shown.look === 'heat') return <HeatKey />;
  if (!scale) return null;
  const { unit, values } = shown.data;
  const count = scale.from.map(() => 0);
  for (const v of values) count[classAt(scale.from, v)]! += 1;
  return (
    <>
      <ul className="hex-legend" aria-label={unitOf(c, unit)}>
        {ranges(lang, unit, scale.from, scale.max)
          .map((r, i) => (
            <li key={r}>
              <i style={paint(scale.colors[i]!, shown.look)} aria-hidden />
              <span className="jm-num">{r}</span>
              <span className="jm-num muted">{c.cells(count[i]!)}</span>
            </li>
          ))
          .reverse()}
      </ul>
      <p className="small">{c.most(valued(lang, unit, scale.max))}</p>
    </>
  );
}
