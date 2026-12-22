import type { Language, LayerGroup, Projection, Theme } from '@jafari/maps';
import { isObject, load, save } from './storage';
import { createStore, useStore } from './store';

export interface Settings {
  language: Language;
  theme: Theme | 'system';
  buildings3d: boolean;
  projection: Projection;
  groups: Record<LayerGroup, boolean>;
  recent: boolean;
}

export const LANGUAGES: readonly Language[] = ['kk', 'ru', 'en'];

function detectLanguage(): Language {
  for (const l of navigator.languages ?? []) {
    const two = LANGUAGES.find((x) => l.toLowerCase().startsWith(x));
    if (two) return two;
  }
  return 'ru';
}

const defaults = (): Settings => ({
  language: detectLanguage(),
  theme: 'system',
  buildings3d: true,
  projection: 'mercator',
  groups: { poi: true, buildings: true, labels: true, transit: true, landcover: true },
  recent: true,
});

function restore(): Settings {
  const d = defaults();
  const s = load('settings', isObject, {});
  const bool = (v: unknown, or: boolean) => (typeof v === 'boolean' ? v : or);
  const g = isObject(s.groups) ? s.groups : {};
  return {
    language: LANGUAGES.find((l) => l === s.language) ?? d.language,
    theme: s.theme === 'dark' || s.theme === 'light' ? s.theme : 'system',
    buildings3d: bool(s.buildings3d, d.buildings3d),
    projection: s.projection === 'globe' ? 'globe' : 'mercator',
    groups: {
      poi: bool(g.poi, true),
      buildings: bool(g.buildings, true),
      labels: bool(g.labels, true),
      transit: bool(g.transit, true),
      landcover: bool(g.landcover, true),
    },
    recent: bool(s.recent, true),
  };
}

export const settings = createStore<Settings>(restore());
export const useSettings = <R>(select: (s: Settings) => R) => useStore(settings, select);

const lightQuery = matchMedia('(prefers-color-scheme: light)');
export const resolvedTheme = createStore<{ theme: Theme }>({ theme: 'dark' });
export const useTheme = () => useStore(resolvedTheme, (s) => s.theme);

function apply() {
  const s = settings.get();
  const theme: Theme = s.theme === 'system' ? (lightQuery.matches ? 'light' : 'dark') : s.theme;
  document.documentElement.dataset.theme = theme;
  document.documentElement.lang = s.language;
  document.querySelector('meta[name=theme-color]')?.setAttribute('content', theme === 'light' ? '#ffffff' : '#131b29');
  resolvedTheme.set({ theme });
}
apply();
lightQuery.addEventListener('change', apply);
settings.subscribe(() => {
  apply();
  save('settings', settings.get());
});
