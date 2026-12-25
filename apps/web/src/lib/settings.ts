import type { Atmosphere, Language, LayerGroup, MapStyle, Profile, Projection, Relief, Theme } from '@jafari/maps';
import { MAP_STYLES, nav, refine } from './nav';
import { isObject, load, save } from './storage';
import { createStore, useStore } from './store';

export interface Settings {
  language: Language;
  /** Of the page. Follows `style`; kept beside it for public/theme.js, which runs first, and for versions before the styles. */
  theme: Theme | 'system';
  /** `system`: Midnight or Light, as the device has it. */
  style: MapStyle | 'system';
  profile: Profile;
  /** Only what stays from visit to visit: a chosen time is in the address. `picture`: the globe wears the picture of the Earth. */
  atmosphere: Omit<Atmosphere, 'sun'> & { sun: 'off' | 'now'; picture: boolean };
  buildings3d: boolean;
  /** Buildings have the colour of their height. */
  heights: boolean;
  projection: Projection;
  groups: Record<LayerGroup, boolean>;
  /** Applies where the dataset has terrain. */
  relief: Record<'shading' | 'contours' | 'surface' | 'slopes', boolean> & { exaggeration: number };
  recent: boolean;
  /** Borders the data calls disputed: dashed instead of solid. */
  disputedDashed: boolean;
}

/** What the page must know of a style before the map is loaded: the same as `STYLES` of the SDK, a test compares them. */
export const STYLE_FACTS: Readonly<Record<MapStyle, { theme: Theme; relief: Partial<Relief>; picture: boolean }>> = {
  midnight: { theme: 'dark', relief: {}, picture: false },
  light: { theme: 'light', relief: {}, picture: false },
  satellite: { theme: 'dark', relief: {}, picture: true },
  tactical: { theme: 'dark', relief: { shading: true, contours: true }, picture: false },
  terrain: { theme: 'light', relief: { shading: true, contours: true }, picture: false },
  mono: { theme: 'light', relief: {}, picture: false },
};
const PROFILES: readonly Profile[] = ['performance', 'balanced', 'ultra'];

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
  style: 'system',
  profile: 'balanced',
  atmosphere: { stars: false, haze: false, sun: 'off', shadows: false, picture: false },
  buildings3d: true,
  heights: false,
  projection: 'mercator',
  groups: { poi: true, buildings: true, labels: true, transit: true, landcover: true },
  // Shading is quiet, lies under everything and explains the empty parts of the map.
  // Contours add lines and labels, and a raised surface costs the graphics card: both on request.
  relief: { shading: true, contours: false, surface: false, slopes: false, exaggeration: 1 },
  recent: true,
  disputedDashed: false,
});

const themeOf = (style: Settings['style']): Settings['theme'] => (style === 'system' ? style : STYLE_FACTS[style].theme);

export function restore(): Settings {
  const d = defaults();
  const s = load('settings', isObject, {});
  const bool = (v: unknown, or: boolean) => (typeof v === 'boolean' ? v : or);
  const g = isObject(s.groups) ? s.groups : {};
  const r = isObject(s.relief) ? s.relief : {};
  const a = isObject(s.atmosphere) ? s.atmosphere : {};
  const theme = s.theme === 'dark' || s.theme === 'light' ? s.theme : 'system';
  const style = s.style === 'system' ? s.style : MAP_STYLES.find((x) => x === s.style);
  return {
    language: LANGUAGES.find((l) => l === s.language) ?? d.language,
    theme,
    // Without a style, or when an older version has changed the theme since, the theme is what was chosen.
    style: style && themeOf(style) === theme ? style : theme === 'dark' ? 'midnight' : theme,
    profile: PROFILES.find((x) => x === s.profile) ?? d.profile,
    atmosphere: { stars: bool(a.stars, false), haze: bool(a.haze, false), sun: a.sun === 'now' ? 'now' : 'off', shadows: bool(a.shadows, false), picture: bool(a.picture, false) },
    buildings3d: bool(s.buildings3d, d.buildings3d),
    heights: bool(s.heights, d.heights),
    projection: s.projection === 'globe' ? 'globe' : 'mercator',
    groups: {
      poi: bool(g.poi, true),
      buildings: bool(g.buildings, true),
      labels: bool(g.labels, true),
      transit: bool(g.transit, true),
      landcover: bool(g.landcover, true),
    },
    relief: {
      shading: bool(r.shading, d.relief.shading),
      contours: bool(r.contours, d.relief.contours),
      surface: bool(r.surface, d.relief.surface),
      slopes: bool(r.slopes, d.relief.slopes),
      exaggeration: typeof r.exaggeration === 'number' && r.exaggeration >= 1 && r.exaggeration <= 3 ? r.exaggeration : d.relief.exaggeration,
    },
    recent: bool(s.recent, true),
    disputedDashed: bool(s.disputedDashed, d.disputedDashed),
  };
}

export const settings = createStore<Settings>(restore());
export const useSettings = <R>(select: (s: Settings) => R) => useStore(settings, select);

const lightQuery = matchMedia('(prefers-color-scheme: light)');
/** What is on the screen now. */
export const resolved = createStore<{ theme: Theme; style: MapStyle }>({ theme: 'dark', style: 'midnight' });
export const useTheme = () => useStore(resolved, (s) => s.theme);
export const useStyle = () => useStore(resolved, (s) => s.style);

/** The style that is asked for: by the link, otherwise by the settings. */
export const wantedStyle = () => nav.get().style ?? settings.get().style;
/** The server has no picture of the ground: Satellite cannot be shown (features/view/StyleOnMap.tsx). */
export const noPicture = createStore<{ yes: boolean }>({ yes: false });

/** Midnight and Light are a matter of taste and of the hour; the others tell what the map shows and belong to the link. */
const linked = (style: Settings['style']) => (style === 'system' || style === 'midnight' || style === 'light' ? null : style);
export function useWantedStyle() {
  const own = useSettings((s) => s.style);
  return useStore(nav, (n) => n.style) ?? own;
}
export function chooseStyle(style: Settings['style']) {
  settings.set({ style, theme: themeOf(style) });
  refine({ style: linked(style) });
}

function apply() {
  const s = settings.get();
  const wanted = wantedStyle();
  const usual: MapStyle = lightQuery.matches ? 'light' : 'midnight';
  const style: MapStyle = wanted === 'system' ? usual : STYLE_FACTS[wanted].picture && noPicture.get().yes ? 'midnight' : wanted;
  const { theme } = STYLE_FACTS[style];
  document.documentElement.dataset.theme = theme;
  document.documentElement.lang = s.language;
  document.querySelector('meta[name=theme-color]')?.setAttribute('content', theme === 'light' ? '#ffffff' : '#131b29');
  resolved.set({ theme, style });
}
// The address gets it with the next move of the map: a link shows the same.
if (!nav.get().style) nav.set({ style: linked(settings.get().style) });
apply();
lightQuery.addEventListener('change', apply);
nav.subscribe(apply);
noPicture.subscribe(apply);
settings.subscribe(() => {
  apply();
  save('settings', settings.get());
});
