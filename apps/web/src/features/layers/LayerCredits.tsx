import { useEffect, useMemo } from 'react';
import { useT } from '../../i18n';
import type { LayerSource } from '../../lib/catalog';
import { useDataset } from '../../lib/data';
import { usePhone } from '../../lib/media';
import { useNav } from '../../lib/nav';
import { openCredit } from '../about/store';
import { SourceLine } from './Fresh';
import { followCatalog, isOn, useCatalog } from './store';

/** Sources of the layers that are on, each once, without those the map itself already names. */
function useLayerSources(): LayerSource[] {
  const list = useCatalog((s) => s.catalog?.layers);
  const choices = useNav((n) => n.layers);
  const dataset = useDataset();
  return useMemo(() => {
    const own = new Set((dataset?.attribution ?? []).map((a) => a.text));
    const found = new Map<string, LayerSource>();
    for (const l of list ?? []) if (l.origin === 'source' && l.source && isOn(l, choices) && !own.has(l.source.attribution)) found.set(l.source.attribution, l.source);
    return [...found.values()];
  }, [list, choices, dataset]);
}

/** Beside the credits of the map. When the line has no room for the names, one link leads to all of them. */
export function LayerCredits() {
  const t = useT();
  const phone = usePhone();
  const sources = useLayerSources();
  if (!sources.length) return null;
  const long = sources.reduce((n, s) => n + s.attribution.length + 2, 0) > (phone ? 24 : 64);
  if (long)
    return (
      <span>
        {', '}
        <a href="#p=about" onClick={(e) => (e.preventDefault(), openCredit('layer-credit'))}>
          {t.catalog.sources(sources.length)}
        </a>
      </span>
    );
  return sources.map((s) => (
    <span key={s.id}>
      {', '}
      <a href={s.url || undefined} target="_blank" rel="noopener noreferrer">
        {s.attribution}
      </a>
    </span>
  ));
}

/** The full list in "About". */
export function LayerSources() {
  const t = useT();
  const sources = useLayerSources();
  const any = useNav((n) => Object.keys(n.layers).length > 0);
  useEffect(() => (any ? followCatalog() : undefined), [any]);
  if (!sources.length) return null;
  return (
    <div className="section" id="layer-credit">
      <h3>{t.catalog.layerSources}</h3>
      {sources.map((s) => (
        <SourceLine key={s.id} source={s} />
      ))}
    </div>
  );
}
