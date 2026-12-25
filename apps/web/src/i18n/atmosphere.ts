const ru = {
  starsFrom: 'Звёзды',
  starsText: 'Каталог ярких звёзд USNO (N. Zacharias и др., 2022), CC BY 4.0. 1423 звезды; места приведены к 2025 году, данные сжаты.',
};
export type AtmosphereDict = typeof ru;

const kk: AtmosphereDict = {
  starsFrom: 'Жұлдыздар',
  starsText: 'USNO жарық жұлдыздар каталогы (N. Zacharias және т. б., 2022), CC BY 4.0. 1423 жұлдыз; орындары 2025 жылға келтірілген, деректер сығылған.',
};

const en: AtmosphereDict = {
  starsFrom: 'Stars',
  starsText: 'USNO Bright Star Catalog (N. Zacharias et al., 2022), CC BY 4.0. 1423 stars; positions brought to 2025, the data packed.',
};

export const atmosphereDict = { kk, ru, en };
