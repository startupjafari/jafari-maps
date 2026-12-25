import type { Language } from '@jafari/maps';
import type { Dated } from '../lib/catalog';

const ru = {
  title: 'Снимки',
  open: 'Снимки',
  openHint: 'из космоса по датам',
  bar: 'Снимок на карте',
  what: 'Чьи снимки показать',
  off: 'Убрать снимок с карты',
  settings: (s: string) => `${s}: выбрать снимок и дату`,
  days: (n: string) => `дат: ${n}`,
  upTo: (s: string) => `до ${s} на точку`,
  date: 'Дата',
  scope: 'Какие даты показать',
  here: 'В центре карты',
  all: 'Все даты',
  shown: 'В центре карты снимок от',
  shownAll: 'На карте сводный снимок:',
  looking: 'Узнаём, когда снимали это место.',
  failed: 'Не удалось узнать даты этого места. Дата самого снимка может отличаться от выбранной.',
  other: (s: string) => `${s}: это место не снимали, показан ближайший более ранний снимок.`,
  nothing: 'В центре карты снимков этого источника нет. Подвиньте карту.',
  later: (s: string) => `Самый ранний снимок этого места сделан ${s}: выберите его или более позднюю дату.`,
  outside: 'Центр карты за пределами этих снимков.',
  far: 'Отсюда снимков не видно: приблизьте карту.',
  closer: 'Приблизить',
  cloud: (s: string) => `облака ${s}`,
  covered: (s: string) => `снято ${s} места`,
  older: 'Раньше',
  newer: 'Позже',
  detail: (m: string, z: number) => `Подробность: ${m} на точку, до масштаба ${z}. Ближе снимок только растягивается.`,
  opacity: 'Непрозрачность',
  about: 'Об этих снимках',
  none: 'Снимков пока нет',
  noneText: 'На этом сервере нет спутниковых снимков. Их загружает администратор в «Обновлениях» или в «Источниках данных».',
  months: ['январь', 'февраль', 'март', 'апрель', 'май', 'июнь', 'июль', 'август', 'сентябрь', 'октябрь', 'ноябрь', 'декабрь'],
  month: (m: string, y: number) => `${m} ${y}`,
  year: (y: number) => `${y} год`,
};
export type SatelliteDict = typeof ru;

const kk: SatelliteDict = {
  title: 'Суреттер',
  open: 'Суреттер',
  openHint: 'ғарыштан, күні бойынша',
  bar: 'Картадағы сурет',
  what: 'Кімнің суреттерін көрсету керек',
  off: 'Суретті картадан алып тастау',
  settings: (s) => `${s}: сурет пен күнді таңдау`,
  days: (n) => `күндер: ${n}`,
  upTo: (s) => `нүктесіне ${s} дейін`,
  date: 'Күні',
  scope: 'Қай күндерді көрсету керек',
  here: 'Карта ортасында',
  all: 'Барлық күн',
  shown: 'Карта ортасындағы суреттің күні:',
  shownAll: 'Картадағы жинақ сурет:',
  looking: 'Бұл жер қашан түсірілгенін анықтап жатырмыз.',
  failed: 'Бұл жердің күндерін білу мүмкін болмады. Суреттің өз күні таңдалғаннан өзгеше болуы мүмкін.',
  other: (s) => `${s}: бұл жер түсірілмеген, оған дейінгі ең жақын сурет көрсетілген.`,
  nothing: 'Карта ортасында бұл дереккөздің суреттері жоқ. Картаны жылжытыңыз.',
  later: (s) => `Бұл жердің ең ерте суреті: ${s}. Соны не кейінгі күнді таңдаңыз.`,
  outside: 'Карта ортасы бұл суреттердің аумағынан тыс.',
  far: 'Мұндай масштабта суреттер көрінбейді: картаны жақындатыңыз.',
  closer: 'Жақындату',
  cloud: (s) => `бұлт ${s}`,
  covered: (s) => `жердің ${s} түсірілген`,
  older: 'Ертерек',
  newer: 'Кейінірек',
  detail: (m, z) => `Анықтығы: нүктесіне ${m}, ${z} масштабына дейін. Одан жақында сурет тек созылады.`,
  opacity: 'Мөлдір еместігі',
  about: 'Бұл суреттер туралы',
  none: 'Суреттер әзірге жоқ',
  noneText: 'Бұл серверде жерсерік суреттері жоқ. Оларды әкімші «Жаңартулар» немесе «Дереккөздер» бөлімінде жүктейді.',
  months: ['қаңтар', 'ақпан', 'наурыз', 'сәуір', 'мамыр', 'маусым', 'шілде', 'тамыз', 'қыркүйек', 'қазан', 'қараша', 'желтоқсан'],
  month: (m, y) => `${y} ж. ${m}`,
  year: (y) => `${y} жыл`,
};

const en: SatelliteDict = {
  title: 'Pictures',
  open: 'Pictures',
  openHint: 'from space, by date',
  bar: 'Picture on the map',
  what: 'Whose pictures to show',
  off: 'Remove the picture from the map',
  settings: (s) => `${s}: choose the picture and its date`,
  days: (n) => `dates: ${n}`,
  upTo: (s) => `up to ${s} per pixel`,
  date: 'Date',
  scope: 'Which dates to show',
  here: 'At the centre',
  all: 'All dates',
  shown: 'At the centre of the map, the picture of',
  shownAll: 'On the map, a mosaic of',
  looking: 'Finding out when this place was photographed.',
  failed: 'The dates of this place could not be found out. The picture itself may be of another date than the chosen one.',
  other: (s) => `${s}: this place was not photographed, the nearest earlier picture is shown.`,
  nothing: 'This source has no pictures of the centre of the map. Move the map.',
  later: (s) => `The earliest picture of this place is of ${s}: choose it or a later date.`,
  outside: 'The centre of the map is outside these pictures.',
  far: 'The pictures cannot be seen from here: zoom in.',
  closer: 'Zoom in',
  cloud: (s) => `clouds ${s}`,
  covered: (s) => `${s} of the place`,
  older: 'Earlier',
  newer: 'Later',
  detail: (m, z) => `Detail: ${m} per pixel, up to zoom ${z}. Closer, the picture is only stretched.`,
  opacity: 'Opacity',
  about: 'About these pictures',
  none: 'There are no pictures yet',
  noneText: 'This server has no satellite pictures. An administrator loads them in “Updates” or in “Data sources”.',
  months: ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'],
  month: (m, y) => `${m} ${y}`,
  year: (y) => `${y}`,
};

export const satelliteDict = { kk, ru, en };

/** The date of a picture as exact as it is: a mosaic of a month has no day. In UTC, as the source counts its days. */
export function pictureDate(lang: Language, ms: number, dated: Dated): string {
  const c = satelliteDict[lang];
  const d = new Date(ms);
  const y = d.getUTCFullYear();
  const m = d.getUTCMonth();
  // A year from this day on: it need not begin in January.
  if (dated === 'year') return m === 0 ? c.year(y) : `${c.month(c.months[m]!, y)} – ${c.month(c.months[m - 1]!, y + 1)}`;
  if (dated === 'month') return c.month(c.months[m]!, y);
  // Chromium has no Kazakh names of months.
  const kk = lang === 'kk';
  return new Intl.DateTimeFormat(kk ? 'ru' : lang, { day: 'numeric', month: kk ? '2-digit' : 'short', year: 'numeric', timeZone: 'UTC' }).format(d);
}
