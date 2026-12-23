import type { DatasetInfo } from '@jafari/maps';

/** Names of the sources as in geosource::registry; a new one is shown by its id. */
const NAMES: Record<string, string> = {
  osm: 'OpenStreetMap',
  naturalearth: 'Natural Earth',
  overture: 'Overture Maps',
  openaddresses: 'OpenAddresses',
  geonames: 'GeoNames',
  'copernicus-dem': 'Copernicus DEM',
};
export const sourceName = (id: string) => NAMES[id] ?? id;

/** The credit of the source that the dataset itself carries. */
export function sourceUrl(d: DatasetInfo | null, id: string): string | undefined {
  const name = sourceName(id).toLowerCase();
  const url = d?.attribution?.find((a) => a.text.toLowerCase().includes(name))?.url;
  return url && /^https?:/.test(url) ? url : undefined;
}
