import type { CatalogLayer } from '../../lib/catalog';
import { STYLE_FACTS, useStyle } from '../../lib/settings';
import { createStore, useStore } from '../../lib/store';
import { cameraStore } from '../../map/controller';
import { useCatalog } from '../layers/store';
import { groundPictures } from '../view/ground';

/** The time the Sun stands at instead of the clock, when somebody has asked for a night or a morning. */
export const daylight = createStore<{ at: Date | null }>({ at: null });

const bySource = (list: readonly CatalogLayer[] | undefined, id: string) => list?.find((l) => (l.source?.id ?? l.id) === id && l.raster && !l.closed) ?? null;
/** The pictures the globe wears, if the server has them. */
export const dayPicture = (list?: readonly CatalogLayer[]) => bySource(list, 'gibs-blue-marble');
export const nightPicture = (list?: readonly CatalogLayer[]) => bySource(list, 'gibs-black-marble');

/** The pictures belong to the globe: they leave between these zooms, before it has become a plane, where the map itself says more. */
export const FADE = [6.2, 4.6] as const;

/**
 * What of them the map has now. Close to the ground they are not seen (`far` is false), but their coarse tiles are there for a fast zoom out.
 * The satellite style has a ground of its own.
 */
export function useGlobePictures(): { far: boolean; day: CatalogLayer | null; night: CatalogLayer | null } {
  const list = useCatalog((s) => s.catalog?.layers);
  const far = useStore(cameraStore, (c) => c.zoom < FADE[0]);
  const own = STYLE_FACTS[useStyle()].picture && groundPictures(list ?? []).length > 0;
  return { far, day: own ? null : dayPicture(list), night: nightPicture(list) };
}
