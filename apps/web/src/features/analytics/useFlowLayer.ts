import { useEffect, useState } from 'react';
import type { FeatureCollection } from '../../lib/geofiles';
import { ensureData, layers, useLayers } from '../places/layers';
import { flowChoice, numbersOf, useFlowChoice } from './flows';

/** The layer the flows are of, with its lines. A shared one is downloaded when it is first needed. */
export function useFlowLayer(): { data: FeatureCollection | null; loading: boolean; error: unknown; gone: boolean } {
  const { layer: id, key } = useFlowChoice();
  const items = useLayers((s) => s.items);
  const layer = items?.find((l) => l.id === id);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    setError(null);
    if (!layer || layer.data) return;
    let off = false;
    ensureData(layer.id).catch((e: unknown) => !off && setError(e));
    return () => {
      off = true;
    };
  }, [layer?.id, !layer?.data]);
  const data = layer?.data ?? null;
  // The number most lines have, until another is chosen; a layer written anew may have lost it.
  useEffect(() => {
    if (!data) return;
    const all = numbersOf(data);
    if (!all.some((n) => n.key === key)) flowChoice.set({ key: all[0]?.key ?? null });
  }, [data, key]);
  return { data, loading: !!layer && !data && !error, error, gone: !!id && !!items && !layer && !layers.get().error };
}
