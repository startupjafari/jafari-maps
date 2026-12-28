import type { LngLat } from '@jafari/maps';
import { createContext, type ReactNode, useContext, useEffect, useMemo } from 'react';
import { useLang } from '../../i18n';
import { type Hit, search } from '../../lib/api';
import { can, useLoad } from '../../lib/data';
import { go, useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { cameraStore } from '../../map/controller';
import { goTo, useBody, zoomOn } from './body';
import { distance, parsePlace } from './geo';

/** What is in the field, and which row the arrows have reached; −1: none. */
export const field = createStore<{ text: string; active: number }>({ text: '', active: -1 });

export interface Row {
  key: string;
  hit: Hit | null;
  position: LngLat;
  open(): void;
}
interface Found {
  rows: Row[];
  /** The dataset has no names to look through; places by numbers are found all the same. */
  off: boolean;
  loading: boolean;
  error: ReturnType<typeof useLoad>['error'];
  reload(): void;
}
const Context = createContext<Found | null>(null);
export const useFound = () => useContext(Context)!;

/** The longer side of what was found, metres. */
export const sizeOf = (b: Hit['bbox'], radius: number) => (b ? Math.max(distance([b[0], (b[1] + b[3]) / 2], [b[2], (b[1] + b[3]) / 2], radius), distance([b[0], b[1]], [b[0], b[3]], radius)) || null : null);

/** The field and the list show the same rows: they are loaded once. */
export function SearchProvider({ children }: { children: ReactNode }) {
  const lang = useLang();
  const { dataset, radius } = useBody();
  const text = useStore(field, (s) => s.text);
  const q = useNav((n) => n.q);
  const open = useNav((n) => n.panel === 'search');
  // A link, or "back".
  useEffect(() => {
    if (q && document.activeElement?.id !== 'search-input') field.set({ text: q, active: -1 });
  }, [q]);
  const place = useMemo(() => parsePlace(text), [text]);
  const asked = text.trim();
  const off = !can(dataset, 'search');
  const { data, loading, error, reload } = useLoad(
    open && !off && !place && asked.length >= 2 ? JSON.stringify([dataset.id, dataset.version, lang, asked]) : null,
    (s) => search({ q: asked.slice(0, 200), lang, dataset: dataset.id, limit: 30, near: cameraStore.get().center }, s),
    { delay: 160, keep: true },
  );
  const value = useMemo((): Found => {
    const hits = place || asked.length < 2 ? [] : (data ?? []);
    const rows: Row[] = place
      ? [{ key: 'place', hit: null, position: place, open: () => (go({ panel: 'here', here: place, q: asked }), goTo(place, Math.max(6, cameraStore.get().zoom), radius)) }]
      : hits.map((hit) => ({
          key: hit.id,
          hit,
          position: hit.position,
          open: () => {
            go({ panel: 'object', object: hit.id, q: asked });
            goTo(hit.position, zoomOn(hit.position, sizeOf(hit.bbox, radius), radius), radius);
          },
        }));
    return { rows, off, loading, error, reload };
  }, [place, asked, data, off, loading, error, reload, radius]);
  return <Context value={value}>{children}</Context>;
}
