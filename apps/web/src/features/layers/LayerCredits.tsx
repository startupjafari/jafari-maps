import { useEffect, useMemo } from 'react';
import { useT } from '../../i18n';
import type { CatalogLayer, LayerSource } from '../../lib/catalog';
import { useDataset } from '../../lib/data';
import { useCreditRoom } from '../../lib/media';
import { useNav } from '../../lib/nav';
import { STYLE_FACTS, useStyle } from '../../lib/settings';
import { openCredit } from '../about/store';
import { useGlobePictures } from '../atmosphere/store';
import { otherCredits } from '../DatasetFacts';
import { useSky } from '../sky/store';
import { groundPictures } from '../view/ground';
import { SourceLine } from './Fresh';
import { followCatalog, isOn, useCatalog } from './store';

/** Sources of the layers that are on and of the pictures under the map, each once, without those the map itself already names. */
function useLayerSources(): LayerSource[] {
  const list = useCatalog((s) => s.catalog?.layers);
  const choices = useNav((n) => n.layers);
  const hexes = useNav((n) => n.hexes);
  const dataset = useDataset();
  const style = useStyle();
  const { far, day, night } = useGlobePictures();
  const flying = useNav((n) => n.sky);
  const orbits = useSky((s) => s.satellites?.source ?? null);
  const heard = useSky((s) => s.sight?.source ?? null);
  const sea = useSky((s) => s.sea);
  return useMemo(() => {
    const ground = STYLE_FACTS[style].picture ? groundPictures(list ?? []) : [];
    const own = new Set((dataset?.attribution ?? []).map((a) => a.text));
    const found = new Map<string, LayerSource>();
    // What the cells of the analytics are counted from.
    const people = !!hexes && hexes.measure !== 'count' && hexes.measure !== 'density';
    const counted = (l: CatalogLayer) => !!hexes && (l.theme === 'population' ? people && l.status !== 'empty' : isOn(l, hexes.layers));
    for (const l of list ?? []) if (l.origin === 'source' && l.source && (isOn(l, choices) || counted(l) || ground.includes(l) || (far && (l === day || l === night))) && !own.has(l.source.attribution)) found.set(l.source.attribution, l.source);
    for (const s of [flying.satellites && orbits, flying.aircraft && heard, ...((flying.ships && sea?.sources) || [])]) if (s) found.set(s.attribution, s);
    return [...found.values()];
  }, [list, choices, hexes, dataset, style, far, day, night, flying, orbits, heard, sea]);
}

/** The other sources of the map and those of the layers. Without room for the names, one link leads to all of them. */
export function LayerCredits() {
  const t = useT();
  const room = useCreditRoom();
  const layers = useLayerSources();
  const dataset = useDataset();
  const sources = useMemo(() => [...otherCredits(dataset).map((a) => ({ name: a.text, url: a.url })), ...layers.map((s) => ({ name: s.attribution, url: s.url }))], [dataset, layers]);
  if (!sources.length) return null;
  if (sources.reduce((n, s) => n + s.name.length + 2, 0) > room)
    return (
      <span>
        {', '}
        <a href="#p=about" onClick={(e) => (e.preventDefault(), openCredit('layer-credit'))}>
          {t.catalog.sources(sources.length)}
        </a>
      </span>
    );
  return sources.map((s) => (
    <span key={s.name}>
      {', '}
      <a href={/^https?:/.test(s.url ?? '') ? s.url : undefined} target="_blank" rel="noopener noreferrer">
        {s.name}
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
