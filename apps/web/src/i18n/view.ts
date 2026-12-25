const ru = {
  styles: { midnight: 'Тёмная', light: 'Светлая', satellite: 'Спутник', tactical: 'Тактическая', terrain: 'Рельеф', mono: 'Монохром' },
  picture: 'Снимок',
  /** The picture has nothing closer than its last zoom. */
  blurred: (zoom: number) => `Подробный до масштаба ${zoom}, ближе он размыт.`,
  noPicture: '«Спутник» недоступен: на сервере нет спутниковых снимков. Их подключает администратор в «Источниках данных».',
  /** The link or the settings ask for it. */
  instead: 'Вместо «Спутника» показана тёмная карта.',
  looking: 'Проверяем, есть ли на сервере спутниковые снимки.',
  unknown: '«Спутник» недоступен: сервер не ответил, какие снимки у него есть.',
  noHeights: 'В этом наборе данных нет высот: цвета показаны, теней склонов и горизонталей нет.',
  partOf: 'Включено темой',
  profile: 'Качество картинки',
  profiles: { performance: 'Экономное', balanced: 'Обычное', ultra: 'Высокое' },
  about: {
    performance: 'Меньше чёткость и расход памяти: для слабых устройств.',
    balanced: 'Чёткость снижается, когда видеокарта не успевает.',
    ultra: 'Чёткость не снижается, нагрузка на видеокарту больше.',
  },
  edges: 'Сглаживание краёв изменится, когда карта откроется снова.',
};
export type ViewDict = typeof ru;

const kk: ViewDict = {
  styles: { midnight: 'Күңгірт', light: 'Ашық', satellite: 'Жерсерік', tactical: 'Тактикалық', terrain: 'Жер бедері', mono: 'Бір түсті' },
  picture: 'Сурет',
  blurred: (zoom) => `${zoom} масштабына дейін анық, одан жақында бұлыңғыр.`,
  noPicture: '«Жерсерік» қолжетімсіз: серверде жерсерік суреттері жоқ. Оларды әкімші «Дереккөздер» бөлімінде қосады.',
  instead: '«Жерсерік» орнына күңгірт карта көрсетілген.',
  looking: 'Серверде жерсерік суреттері бар-жоғын тексеріп жатырмыз.',
  unknown: '«Жерсерік» қолжетімсіз: сервер қандай суреттері бар екенін айтпады.',
  noHeights: 'Бұл деректер жинағында биіктіктер жоқ: түстер көрсетілген, беткей көлеңкелері мен горизонтальдар жоқ.',
  partOf: 'Тақырып қосқан',
  profile: 'Сурет сапасы',
  profiles: { performance: 'Үнемді', balanced: 'Қалыпты', ultra: 'Жоғары' },
  about: {
    performance: 'Анықтығы төмен, жадты аз алады: әлсіз құрылғыларға арналған.',
    balanced: 'Бейнекарта үлгермесе, анықтық төмендейді.',
    ultra: 'Анықтық төмендемейді, бейнекартаға жүктеме көбірек.',
  },
  edges: 'Шеттердің тегістелуі карта қайта ашылғанда өзгереді.',
};

const en: ViewDict = {
  styles: { midnight: 'Midnight', light: 'Light', satellite: 'Satellite', tactical: 'Tactical', terrain: 'Terrain', mono: 'Mono' },
  picture: 'Picture',
  blurred: (zoom) => `Detailed up to zoom ${zoom}, blurred closer.`,
  noPicture: 'Satellite is not available: the server has no satellite pictures. An administrator adds them in “Data sources”.',
  instead: 'The dark map is shown instead of Satellite.',
  looking: 'Checking whether the server has satellite pictures.',
  unknown: 'Satellite is not available: the server did not say which pictures it has.',
  noHeights: 'This dataset has no heights: the colours are shown, hill shading and contour lines are not.',
  partOf: 'Switched on by the theme',
  profile: 'Picture quality',
  profiles: { performance: 'Economy', balanced: 'Normal', ultra: 'High' },
  about: {
    performance: 'Less sharp and less memory: for weak devices.',
    balanced: 'Less sharp while the graphics card cannot keep up.',
    ultra: 'Always sharp, more work for the graphics card.',
  },
  edges: 'Smoothing of edges changes when the map is opened again.',
};

export const viewDict = { kk, ru, en };
