import type { LngLat } from '@jafari/maps';
import { createContext, createElement, type ReactNode, useContext, useMemo } from 'react';
import type { Hit } from '../../lib/api';
import { parseCoords } from '../../lib/geo';
import { go, nav, useNav } from '../../lib/nav';
import { reveal } from '../../map/controller';
import { parsePlace } from '../planet/geo';
import { sawAt, seek } from '../object/seen';
import { remember, searchUi, useRecents, useSearchUi } from './store';
import { usePlaceSearch } from './usePlaceSearch';
import { openElsewhere, openWorld, useElsewhere, worldsCalled } from './worlds';

export type Option = { key: string; run(): void } & (
  | { kind: 'hit'; hit: Hit }
  | { kind: 'elsewhere'; body: string | null; hit: Hit }
  | { kind: 'world'; body: string | null }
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
  if (nav.get().body) {
    seek(hit.position);
    return go({ panel: 'object', object: hit.id, q: keepQuery });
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
  const body = useNav((n) => n.body);
  // Another body has no list of what was submitted: its field always offers.
  const live = useNav((n) => n.panel === 'search') && body !== null ? true : typing;
  const coords = useMemo(() => (body ? parsePlace(text) : parseCoords(text)), [text, body]);
  const asked = live && !coords ? text : '';
  const { data, loading, error, reload } = usePlaceSearch(asked, { limit: body ? 30 : 7, delay: 140, keep: true });
  const { hits: elsewhere, loading: looking } = useElsewhere(asked);
  const options = useMemo((): Option[] => {
    if (coords)
      return [
        {
          kind: 'coords',
          key: 'coords',
          position: coords,
          run() {
            done();
            if (body) seek(coords);
            go({ panel: 'here', here: coords, ...(body ? { q: text.trim() } : {}) });
            if (!body) reveal(coords, { force: true, zoom: 16 });
          },
        },
      ];
    if (text.trim().length < 2) return recent.map((r) => ({ kind: 'recent', key: `r-${r}`, text: r, run: () => (body ? searchUi.set({ text: r, typing: true, active: -1 }) : submitQuery(r)) }));
    // What is here comes first; another world itself only if it is called by its whole name.
    const worlds = worldsCalled(text).map((w) => ({ kind: 'world' as const, key: `w-${w.body}`, body: w.body, exact: w.exact, run: () => (done(), openWorld(w.body)) }));
    return [
      ...worlds.filter((w) => w.exact),
      ...(data ?? []).map((hit) => ({ kind: 'hit' as const, key: hit.id, hit, run: () => openHit(hit, body ? text.trim() : '') })),
      ...elsewhere.map((x) => ({ kind: 'elsewhere' as const, key: `${x.body}-${x.hit.id}`, ...x, run: () => (done(), remember(x.hit.name), openElsewhere(x)) })),
      ...worlds.filter((w) => !w.exact),
    ];
  }, [coords, text, recent, data, elsewhere, body]);
  const busy = loading || looking;
  const value = useMemo(() => ({ options, loading: busy, error, reload }), [options, busy, error, reload]);
  return createElement(Context, { value }, children);
}
