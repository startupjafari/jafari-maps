import type { Language } from '@jafari/maps';
import { settings, useSettings } from '../lib/settings';
import { createStore, useStore } from '../lib/store';
import type { Dict } from './ru';

const loaders: Record<Language, () => Promise<{ default: Dict }>> = {
  kk: () => import('./kk'),
  ru: () => import('./ru'),
  en: () => import('./en'),
};
export const LANGUAGE_NAMES: Record<Language, string> = { kk: 'Қазақша', ru: 'Русский', en: 'English' };

const current = createStore<{ dict: Dict | null }>({ dict: null });

/** Dictionaries are separate chunks: a visitor downloads one language. */
export async function loadLanguage(l: Language) {
  const { default: dict } = await loaders[l]();
  if (settings.get().language === l) current.set({ dict });
}
let shown: Language = settings.get().language;
settings.subscribe(() => {
  const l = settings.get().language;
  if (l !== shown) void loadLanguage((shown = l));
});

export const useT = (): Dict => useStore(current, (s) => s.dict)!;
export const useHasDict = () => useStore(current, (s) => s.dict !== null);
export const useLang = () => useSettings((s) => s.language);
/** Outside React; valid after the first dictionary has loaded. */
export const t = () => current.get().dict!;
