import { useLang } from '../../i18n';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { weatherDict } from '../../i18n/weather';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { opacityOf, useOpacities } from '../layers/store';
import { labelled, scaleOf } from './scale';
import './weather.css';

/** What the colours mean, as pale as they are on the map. */
export function ScaleKey({ layer: l, name }: { layer: CatalogLayer; name?: string }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const opacity = opacityOf(l, useOpacities());
  if (!l.legend.length) return null;
  const paint = (color: string) => ({ background: `color-mix(in srgb, ${color} ${Math.round(opacity * 100)}%, var(--jf-surface))` });
  const scale = scaleOf(l.legend);
  if (!scale)
    return (
      <ul className="legend" aria-label={name ?? c.scale}>
        {l.legend.map((e, i) => (
          <li key={i}>
            <i style={paint(e.color)} aria-hidden />
            {nameOf(e.names, lang, '—')}
          </li>
        ))}
      </ul>
    );
  const words = labelled(scale.steps);
  const title = c.scaleIn(unitName(scale.unit, lang));
  return (
    <div className="color-scale">
      <p className="color-scale__title muted">{name ? `${name}, ${unitName(scale.unit, lang)}` : title}</p>
      <div className="color-scale__steps" aria-hidden>
        {scale.steps.map((s, i) => (
          <span key={i}>
            <i style={paint(s.color)} />
            {words[i] && <b className="jm-num">{num(lang, s.from!, 1).replace('-', '\u2212')}</b>}
          </span>
        ))}
      </div>
      <ul className="jm-sr" aria-label={title}>
        {l.legend.map((e, i) => (
          <li key={i}>{nameOf(e.names, lang, '—')}</li>
        ))}
      </ul>
    </div>
  );
}
