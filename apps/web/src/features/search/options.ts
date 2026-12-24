import type { LngLat } from '@jafari/maps';
import { createContext, createElement, type ReactNode, useContext, useMemo } from 'react';
import type { Hit } from '../../lib/api';
import { parseCoords } from '../../lib/geo';
import { go } from '../../lib/nav';
import { reveal } from '../../map/controller';
import { sawAt } from '../object/seen';
import { remember, searchUi, useRecents, useSearchUi } from './store';
import { usePlaceSearch } from './usePlaceSearch';

export type Option = { key: string; run(): void } & (
  | { kind: 'hit'; hit: Hit }
  | { kind: 'recent'; text: string }
  | { kind: 'coords'; position: LngLat }
);

const done = () => searchUi.set({ typing: false, active: -1 });

export function openHit(hit: Hit, keepQuery: string) {
  done();
  remember(keepQuery || hit.name);
  // Not objects: there is no card behind them, only what is around. The id
  // of a postcode is one of the houses that use it.
  if (hit.class === 'coordinate' || hit.class === 'postcode') {
    go({ panel: 'here', here: hit.position });
    return reveal(hit.position, { force: true, zoom: hit.class === 'postcode' ? 14 : 16 });
  }
  sawAt(hit.id, hit.position);
  go({ panel: 'object', object: hit.id, q: keepQuery });
  reveal(hit.position, { bbox: hit.bbox, force: true, zoom: 16 });
}

export const submitQuery = (q: string) => {
  searchUi.set({ text: q, typing: false, active: -1, area: null });
  remember(q);
  go({ panel: 'search', q, object: null });
};

interface Options {
  options: Option[];
  loading: boolean;
  error: ReturnType<typeof usePlaceSearch>['error'];
  reload(): void;
}
const Context = createContext<Options>({ options: [], loading: false, error: null, reload() {} });
/** What the field offers right now; index 0 is drawn next to the field. */
export const useOptions = () => useContext(Context);

/** The field and the list must agree on the options, so they are loaded once. */
export function OptionsProvider({ children }: { children: ReactNode }) {
  const text = useSearchUi((s) => s.text);
  const typing = useSearchUi((s) => s.typing);
  const recent = useRecents();
  const coords = useMemo(() => parseCoords(text), [text]);
  const { data, loading, error, reload } = usePlaceSearch(typing && !coords ? text : '', { limit: 7, delay: 140, keep: true });
  const options = useMemo((): Option[] => {
    if (coords)
      return [
        {
          kind: 'coords',
          key: 'coords',
          position: coords,
          run() {
            done();
            go({ panel: 'here', here: coords });
            reveal(coords, { force: true, zoom: 16 });
          },
        },
      ];
    if (text.trim().length < 2) return recent.map((r) => ({ kind: 'recent', key: `r-${r}`, text: r, run: () => submitQuery(r) }));
    return (data ?? []).map((hit) => ({ kind: 'hit', key: hit.id, hit, run: () => openHit(hit, '') }));
  }, [coords, text, recent, data]);
  const value = useMemo(() => ({ options, loading, error, reload }), [options, loading, error, reload]);
  return createElement(Context, { value }, children);
}
