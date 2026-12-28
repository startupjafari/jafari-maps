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
  analytics: part(() => import('./analytics/AnalyticsSheet')),
  places: part(() => import('./places/PlacesSheet')),
  measure: part(() => import('./measure/MeasureSheet')),
  about: part(() => import('./about/AboutSheet')),
};

/** A part that did not load leaves the map without it. */
const quiet = (load: () => Promise<{ default: ComponentType }>) => lazy(() => load().catch(() => ({ default: () => null })));

/** Jafari Nano is over the map of every world and stays on the way between them. */
export const NanoOnMap = quiet(() => import('./nano/NanoOnMap'));
/** What draws on the map or over it whatever panel is open. Each part decides itself whether it has something to show. */
export const ON_MAP: readonly { id: string; View: ComponentType }[] = [
  { id: 'style', View: quiet(() => import('./view/StyleOnMap')) },
  { id: 'sky', View: quiet(() => import('./atmosphere/SkyOnMap')) },
  { id: 'flyers', View: quiet(() => import('./sky/FlyersOnMap')) },
  { id: 'times', View: quiet(() => import('./weather/TimesOnMap')) },
  { id: 'analytics', View: quiet(() => import('./analytics/AnalyticsOnMap')) },
  { id: 'command', View: quiet(() => import('./command/CommandCenter')) },
  { id: 'hub-area', View: quiet(() => import('./hub/AreaOnMap')) },
  { id: 'watch', View: quiet(() => import('./nano/WatchOnMap')) },
  { id: 'showcase', View: quiet(() => import('./nano/Showcase')) },
  { id: 'buildings', View: quiet(() => import('./buildings/BuildingsOnMap')) },
];
