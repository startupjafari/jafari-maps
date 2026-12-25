import { type ComponentType, lazy } from 'react';
import type { Panel } from '../lib/nav';

type Sheet = ComponentType<{ onClose(): void }>;
const part = <T,>(load: () => Promise<{ default: ComponentType<T> }>) => ({ load, View: lazy(load) });

/**
 * What App.tsx shows for an open panel. A new one is a line here and a name less in `COMING` of lib/nav.ts. Loaded on demand and, once
 * the map is up, ahead of demand. `command` is not here: its sheet belongs to a mode that is on without it (ON_MAP).
 */
export const PANELS: { readonly [P in Panel]?: { load(): Promise<{ default: Sheet }>; View: Sheet } } = {
  route: part(() => import('./route/RouteSheet')),
  layers: part(() => import('./layers/LayersSheet')),
  stats: part(() => import('./statistics/StatisticsSheet')),
  weather: part(() => import('./weather/WeatherSheet')),
  satellite: part(() => import('./satellite/SatelliteSheet')),
  analytics: part(() => import('./analytics/AnalyticsSheet')),
  places: part(() => import('./places/PlacesSheet')),
  measure: part(() => import('./measure/MeasureSheet')),
  view: part(() => import('./view/ViewSheet')),
  tour: part(() => import('./tour/TourSheet')),
  about: part(() => import('./about/AboutSheet')),
};

/** A part that did not load leaves the map without it. */
const quiet = (load: () => Promise<{ default: ComponentType }>) => lazy(() => load().catch(() => ({ default: () => null })));

/** What draws on the map or over it whatever panel is open. Each part decides itself whether it has something to show. */
export const ON_MAP: readonly { id: string; View: ComponentType }[] = [
  { id: 'style', View: quiet(() => import('./view/StyleOnMap')) },
  { id: 'sky', View: quiet(() => import('./atmosphere/SkyOnMap')) },
  { id: 'times', View: quiet(() => import('./weather/TimesOnMap')) },
  { id: 'analytics', View: quiet(() => import('./analytics/AnalyticsOnMap')) },
  { id: 'command', View: quiet(() => import('./command/CommandCenter')) },
  { id: 'hub-area', View: quiet(() => import('./hub/AreaOnMap')) },
  { id: 'compare', View: quiet(() => import('./satellite/CompareOnMap')) },
  { id: 'tour', View: quiet(() => import('./tour/TourOnMap')) },
  { id: 'buildings', View: quiet(() => import('./buildings/BuildingsOnMap')) },
];
