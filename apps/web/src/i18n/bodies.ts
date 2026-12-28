import type { Language } from '@jafari/maps';

/** The switch between bodies: the only words of other bodies that the map of the Earth has. */
export const bodiesDict: Record<Language, { names: Record<string, string>; go: Record<string, string> }> = {
  kk: { names: { earth: 'Жер', moon: 'Ай' }, go: { earth: 'Жер картасына оралу', moon: 'Ай картасын ашу' } },
  ru: { names: { earth: 'Земля', moon: 'Луна' }, go: { earth: 'Вернуться к карте Земли', moon: 'Открыть карту Луны' } },
  en: { names: { earth: 'Earth', moon: 'Moon' }, go: { earth: 'Back to the map of the Earth', moon: 'Open the map of the Moon' } },
};
