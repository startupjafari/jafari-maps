import type { Camera } from '@jafari/maps';
import { useMemo } from 'react';
import { useLang } from '../../i18n';
import { bodiesDict } from '../../i18n/bodies';
import { type Hit, search } from '../../lib/api';
import { bodyOf, can, datasets, useLoad } from '../../lib/data';
import { nav, toBody, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { sawAt, seek } from '../object/seen';

/** Another world than the one on the map: `null` is the Earth. */
export interface Elsewhere {
  body: string | null;
  hit: Hit;
}
/** Below it the server guesses: "Алтай" for "Алматы" may help at home, of another world it is noise. */
const SURE = 0.7;
const MOST = 3;

/** The dataset of the world the page is about. */
export function useWorldDataset() {
  const body = useNav((n) => n.body);
  return useStore(datasets, (s) => (body ? (s.bodies.find((d) => bodyOf(d) === body) ?? null) : s.current));
}

/** The best of what the same words find in the other worlds of this server. */
export function useElsewhere(q: string): { hits: Elsewhere[]; loading: boolean } {
  const lang = useLang();
  const here = useNav((n) => n.body);
  const { current, bodies } = useStore(datasets, (s) => s);
  const others = useMemo(() => [...(here && current ? [{ body: null, d: current }] : []), ...bodies.filter((d) => bodyOf(d) !== here).map((d) => ({ body: bodyOf(d), d }))].filter((x) => can(x.d, 'search')), [here, current, bodies]);
  const text = q.trim().slice(0, 200);
  const { data, loading } = useLoad(
    text.length >= 2 && others.length ? JSON.stringify([text, lang, others.map((x) => [x.d.id, x.d.version])]) : null,
    async (signal) => {
      // One world that does not answer does not take the others away.
      const found = await Promise.all(others.map(({ body, d }) => search({ q: text, lang, dataset: d.id, limit: MOST }, signal).then((hits) => hits.map((hit) => ({ body, hit })), () => [])));
      return found.flat().filter((x) => x.hit.score >= SURE);
    },
    { delay: 140, keep: true },
  );
  return { hits: text.length >= 2 ? (data ?? []) : [], loading };
}

/** The worlds that are called so, in any of the languages; `exact`: the whole name is there. */
export function worldsCalled(q: string): { body: string | null; exact: boolean }[] {
  const text = q.trim().toLowerCase();
  if (text.length < 2) return [];
  const { current, bodies } = datasets.get();
  const here = nav.get().body;
  return [...(current ? [null] : []), ...bodies.map(bodyOf)]
    .filter((b) => b !== here)
    .flatMap((body) => {
      const names = Object.values(bodiesDict).map((d) => d.names[body ?? 'earth']?.toLowerCase() ?? '');
      return names.some((n) => n.startsWith(text)) ? [{ body, exact: names.includes(text) }] : [];
    });
}

/** A look from where the thing is seen with what is around it. */
function cameraOf({ position, bbox }: Hit, body: string | null): Camera {
  const wide = bbox ? Math.max(bbox[2] - bbox[0], bbox[3] - bbox[1]) : 0;
  // How large a thing of another body is says its card, which then comes closer.
  const zoom = body ? 4 : wide > 0.02 ? Math.min(16, Math.max(3, Math.log2(360 / wide))) : 15;
  return { center: position, zoom, bearing: 0, pitch: 0 };
}

export function openElsewhere({ body, hit }: Elsewhere) {
  const camera = cameraOf(hit, body);
  if (!body && (hit.class === 'coordinate' || hit.class === 'postcode')) return toBody(null, { panel: 'here', here: hit.position, q: '', camera });
  if (body) seek(hit.position);
  else sawAt(hit.id, hit.position);
  toBody(body, { panel: 'object', object: hit.id, q: '', camera });
}
export const openWorld = (body: string | null) => toBody(body, { panel: null, q: '' });

