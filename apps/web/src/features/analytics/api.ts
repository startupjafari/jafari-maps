import type { Bounds } from '@jafari/maps';
import { ApiError, isAbort } from '../../lib/api';
import type { LayerChoices, Measure } from '../../lib/nav';
import { asked, type HexAnswer, ofObjects, readHexes } from './model';

export interface HexRequest {
  dataset: string;
  bbox: Bounds;
  /** One of the two. */
  zoom?: number;
  resolution?: number;
  measure: Measure;
  layers: LayerChoices;
  /** What the names of the objects of a layer must have. */
  words: Readonly<Record<string, string>>;
}
export function bodyOf(r: HexRequest) {
  return {
    dataset: r.dataset,
    bbox: asked(r.bbox),
    ...(r.resolution === undefined ? { resolution: 'auto', zoom: Math.min(24, Math.max(0, +r.zoom!.toFixed(2))) } : { resolution: r.resolution }),
    measure: r.measure,
    layers: ofObjects(r.measure) ? Object.entries(r.layers).map(([id, c]) => ({ id, categories: typeof c === 'object' ? c : [], q: (r.words[id] ?? '').trim().slice(0, 200) })) : [],
  };
}

const KEPT = 24;
/** Answers with their tags, the latest used at the end. They are asked for again every time, but the server need not send them. */
const kept = new Map<string, { tag: string; data: HexAnswer }>();

export async function getHexes(r: HexRequest, signal?: AbortSignal): Promise<HexAnswer> {
  const body = JSON.stringify(bodyOf(r));
  const known = kept.get(body);
  let res: Response;
  try {
    res = await fetch('/api/v1/analytics/hexes', { method: 'POST', signal, credentials: 'same-origin', headers: { 'content-type': 'application/json', ...(known && { 'if-none-match': known.tag }) }, body });
  } catch (e) {
    if (isAbort(e)) throw e;
    throw new ApiError('offline', 0, 'network error');
  }
  if (res.status === 304 && known) {
    kept.delete(body);
    kept.set(body, known);
    return known.data;
  }
  const json: unknown = await res.json().catch((e: unknown) => {
    if (isAbort(e)) throw e;
  });
  if (!res.ok) {
    const error = (json as { error?: { code?: string; message?: string } } | undefined)?.error;
    throw new ApiError(error?.code ?? 'server', res.status, error?.message ?? res.statusText, Number(res.headers.get('retry-after')) || null);
  }
  const data = readHexes(json);
  if (!data) throw new ApiError('bad_response', res.status, 'not an answer about cells');
  const tag = res.headers.get('etag');
  kept.delete(body);
  if (tag) kept.set(body, { tag, data });
  if (kept.size > KEPT) kept.delete(kept.keys().next().value!);
  return data;
}
