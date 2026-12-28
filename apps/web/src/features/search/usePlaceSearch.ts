import type { Bounds } from '@jafari/maps';
import { useMemo } from 'react';
import { useLang } from '../../i18n';
import { search } from '../../lib/api';
import { can, useLoad } from '../../lib/data';
import { cameraStore } from '../../map/controller';
import { useWorldDataset } from './worlds';

/** Hits for a query near the map centre. The centre is read when the query is
 *  sent: moving the map must not reload a list the user is reading. */
export function usePlaceSearch(q: string, o: { limit: number; delay?: number; bbox?: Bounds | null; keep?: boolean }) {
  const lang = useLang();
  const dataset = useWorldDataset();
  const text = q.trim();
  const key = useMemo(
    () => (text.length >= 2 && dataset && can(dataset, 'search') ? JSON.stringify([dataset.id, dataset.version, lang, text, o.limit, o.bbox]) : null),
    [text, dataset, lang, o.limit, o.bbox],
  );
  return useLoad(
    key,
    (signal) =>
      search(
        { q: text.slice(0, 200), lang, dataset: dataset!.id, limit: o.limit, bbox: o.bbox ?? undefined, near: cameraStore.get().center },
        signal,
      ),
    { delay: o.delay, keep: o.keep },
  );
}
