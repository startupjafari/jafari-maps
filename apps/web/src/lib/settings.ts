import type { Language, MapStyle, Profile, Relief, Theme } from '@jafari/maps';
import { MAP_STYLES, nav, refine } from './nav';
import { isObject, load, save } from './storage';
import { createStore, useStore } from './store';

export interface Settings {
  language: Language;
  /** Of the page. Follows `style`; kept beside it for public/theme.js, which runs first, and for versions before the styles. */
  theme: Theme | 'system';
  /** `system`: Midnight or Light, as the device has it. */
  style: MapStyle | 'system';
  /** Not a choice: found by map/quality.ts, which also remembers it. */
  profile: Profile;
  recent: boolean;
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
  recent: true,
});

const themeOf = (style: Settings['style']): Settings['theme'] => (style === 'system' ? style : STYLE_FACTS[style].theme);

export function restore(): Settings {
  const d = defaults();
  const s = load('settings', isObject, {});
  const bool = (v: unknown, or: boolean) => (typeof v === 'boolean' ? v : or);
  const theme = s.theme === 'dark' || s.theme === 'light' ? s.theme : 'system';
  const style = s.style === 'system' ? s.style : MAP_STYLES.find((x) => x === s.style);
  return {
    language: LANGUAGES.find((l) => l === s.language) ?? d.language,
    theme,
    // Without a style, or when an older version has changed the theme since, the theme is what was chosen.
    style: style && themeOf(style) === theme ? style : theme === 'dark' ? 'midnight' : theme,
    profile: d.profile,
    recent: bool(s.recent, true),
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
