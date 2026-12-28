import { IconButton } from '@jafari/maps-ui';
import { ChevronRight, EyeOff, Hexagon } from 'lucide-react';
import { useLang } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { nameOf } from '../../lib/catalog';
import { go, type Hexes, useNav } from '../../lib/nav';
import { useCatalog } from '../layers/store';
import { Strip } from './Legend';
import { ofObjects } from './model';
import { isEmpty, NOTHING, takeOff, useHexes } from './store';

/** Over the map while something is counted on it: colours say nothing without their numbers. */
export function AnalyticsBar() {
  const c = analyticsDict[useLang()];
  const hexes = useNav((n) => n.hexes);
  const panel = useNav((n) => n.panel);
  const { shown, loading, error } = useHexes((s) => s);
  const name = useSubject(hexes ?? NOTHING);
  if (!hexes || isEmpty(hexes) || panel === 'analytics') return null;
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

/** What the colours are about, in the words of the person who asked: `Pharmacies`, not `Objects`. */
function useSubject(hexes: Pick<Hexes, 'measure' | 'layers'>): string {
  const lang = useLang();
  const c = analyticsDict[lang];
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  if (!ofObjects(hexes.measure)) return c.livePeople;
  const ids = Object.keys(hexes.layers);
  const name = (id: string) => nameOf(layers.find((l) => l.id === id)?.names ?? {}, lang, id);
  return !ids.length ? c.title : ids.length === 1 ? name(ids[0]!) : c.andMore(name(ids[0]!), ids.length - 1);
}
