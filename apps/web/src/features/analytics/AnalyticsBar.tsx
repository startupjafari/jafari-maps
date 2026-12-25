import { IconButton } from '@jafari/maps-ui';
import { ChevronRight, EyeOff, Hexagon } from 'lucide-react';
import { useLang } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { go, useNav } from '../../lib/nav';
import { Strip } from './Legend';
import { ofObjects } from './model';
import { takeOff, useHexes } from './store';

/** Over the map while something is counted on it: colours say nothing without their numbers. */
export function AnalyticsBar() {
  const c = analyticsDict[useLang()];
  const hexes = useNav((n) => n.hexes);
  const panel = useNav((n) => n.panel);
  const { shown, loading, error } = useHexes((s) => s);
  if (!hexes || panel === 'analytics' || panel === 'command') return null;
  // The words belong to what is on the map now.
  const name = c.measures[shown?.measure ?? hexes.measure];
  const open = () => go({ panel: 'analytics' });
  return (
    <section className="over" aria-label={c.bar}>
      <div className="over__head">
        <button type="button" className="over__open" aria-label={c.settings(name)} onClick={open}>
          <Hexagon size={18} aria-hidden />
          <span>{name}</span>
          <ChevronRight size={16} aria-hidden />
        </button>
        <IconButton label={c.off} icon={EyeOff} onClick={takeOff} />
      </div>
      {shown?.data.cells.length ? (
        <>
          <Strip shown={shown} />
          {shown.data.partial && <p className="muted small">{c.partial}</p>}
          {shown.data.estimated && <p className="muted small">{c.estimated}</p>}
          {error && <p className="small timeline__past">{c.before}</p>}
        </>
      ) : (
        <p className="muted small" role="status">
          {loading ? c.counting : error ? (error.code === 'no_population_data' ? c.noPeople : c.failed) : shown ? (!ofObjects(shown.measure) ? c.nobody : c.nothing) : c.noLayers}
        </p>
      )}
    </section>
  );
}
