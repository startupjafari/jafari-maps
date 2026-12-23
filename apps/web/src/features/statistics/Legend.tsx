import { useT } from '../../i18n';
import { useValue, type View } from './store';

/** Spans only: it stands in a button on the map as well. */
export function Legend({ view, missing }: { view: View; missing: number }) {
  const t = useT();
  const v = useValue();
  const n = (x: number) => v.number(view.indicator, x);
  return (
    <span className="stat-legend">
      {view.classes
        .map((c, i) => (
          <span key={i}>
            {/* As pale as on the map. */}
            <i style={{ background: `color-mix(in srgb, ${view.colors[i]} ${view.opacity * 100}%, transparent)` }} aria-hidden />
            <span className="jm-num">{c.min === c.max ? n(c.min) : t.stats.class(n(c.min), n(c.max))}</span>
          </span>
        ))
        .reverse()}
      {missing > 0 && (
        <span>
          <i data-empty aria-hidden />
          <span>{t.stats.noDataCount(missing)}</span>
        </span>
      )}
    </span>
  );
}
