import type { SatKind } from '../lib/flyers';

type Eight = readonly [string, string, string, string, string, string, string, string];
type Four = readonly [string, string, string, string];

/** Passes of satellites over a place. Sides begin in the north and go through the east. */
const ru = {
  here: 'Что пролетит над головой',
  overYou: 'Когда пролетит над вами',
  over: (name: string) => `Когда пролетит: ${name}`,
  center: 'Место взято по центру карты.',
  mine: 'Показать для моего места',
  eye: 'видно глазом',
  lit: 'освещён Солнцем',
  today: (time: string) => `Сегодня в ${time}`,
  tomorrow: (time: string) => `Завтра в ${time}`,
  now: 'Сейчас',
  left: (d: string) => `ещё ${d}`,
  way: (from: number, to: number) => `${FROM.ru[from]} ${TO.ru[to]}`,
  stays: (at: number) => IN.ru[at]!,
  heights: ['низко', 'на средней высоте', 'высоко', 'почти над головой'] as Four,
  always: 'Всегда на небе',
  clear: 'Видно при ясном небе.',
  clock: 'Время по вашим часам.',
  all: (n: string) => `Показать ещё ${n}`,
  noneSeen: (until: string) => `До ${until} глазом не увидеть.`,
  none: (until: string) => `До ${until} высоко над горизонтом не поднимется.`,
  nobody: (until: string) => `До ${until} никто не пролетит.`,
  old: 'Данные об орбитах на сервере устарели, пролёты не рассчитать.',
  names: { iss: 'МКС', css: 'Станция «Тяньгун»' },
  kinds: { station: 'космическая станция', kazakhstan: 'спутник Казахстана' } as Partial<Record<SatKind, string>>,
};
export type PassesDict = typeof ru;

const kk: PassesDict = {
  here: 'Төбеден не ұшып өтеді',
  overYou: 'Сіздің үстіңізден қашан өтеді',
  over: (name) => `Қашан ұшып өтеді: ${name}`,
  center: 'Орын картаның ортасы бойынша алынды.',
  mine: 'Менің орным үшін көрсету',
  eye: 'көзге көрінеді',
  lit: 'Күн сәулесі түсіп тұр',
  today: (time) => `Бүгін, ${time}`,
  tomorrow: (time) => `Ертең, ${time}`,
  now: 'Қазір',
  left: (d) => `тағы ${d}`,
  way: (from, to) => `${FROM.kk[from]} ${TO.kk[to]}`,
  stays: (at) => IN.kk[at]!,
  heights: ['төмен', 'орташа биіктікте', 'биікте', 'дәл төбеде дерлік'],
  always: 'Әрқашан аспанда',
  clear: 'Аспан ашық болса көрінеді.',
  clock: 'Уақыт сіздің сағатыңыз бойынша.',
  all: (n) => `Тағы ${n} көрсету`,
  noneSeen: (until) => `${until} дейін көзге көрінбейді.`,
  none: (until) => `${until} дейін көкжиектен биік көтерілмейді.`,
  nobody: (until) => `${until} дейін ешкім ұшып өтпейді.`,
  old: 'Сервердегі орбита деректері ескірген, ұшып өту уақытын есептеу мүмкін емес.',
  names: { iss: 'ХҒС', css: '«Тяньгун» станциясы' },
  kinds: { station: 'ғарыш станциясы', kazakhstan: 'Қазақстан жерсерігі' },
};

const en: PassesDict = {
  here: 'What will fly overhead',
  overYou: 'When it flies over you',
  over: (name) => `When it flies over: ${name}`,
  center: 'The place is taken from the centre of the map.',
  mine: 'Show for my place',
  eye: 'seen by eye',
  lit: 'lit by the Sun',
  today: (time) => `Today at ${time}`,
  tomorrow: (time) => `Tomorrow at ${time}`,
  now: 'Now',
  left: (d) => `${d} more`,
  way: (from, to) => `${FROM.en[from]} ${TO.en[to]}`,
  stays: (at) => IN.en[at]!,
  heights: ['low', 'halfway up', 'high', 'nearly overhead'],
  always: 'Always in the sky',
  clear: 'Seen when the sky is clear.',
  clock: 'Times are by your clock.',
  all: (n) => `Show ${n} more`,
  noneSeen: (until) => `Not to be seen by eye until ${until}.`,
  none: (until) => `Does not rise high above the horizon until ${until}.`,
  nobody: (until) => `Nothing flies over until ${until}.`,
  old: 'The orbits on the server are out of date, passes cannot be computed.',
  names: { iss: 'International Space Station', css: 'Tiangong station' },
  kinds: { station: 'space station', kazakhstan: 'satellite of Kazakhstan' },
};

const FROM: Record<'ru' | 'kk' | 'en', Eight> = {
  ru: ['с севера', 'с северо-востока', 'с востока', 'с юго-востока', 'с юга', 'с юго-запада', 'с запада', 'с северо-запада'],
  kk: ['солтүстіктен', 'солтүстік-шығыстан', 'шығыстан', 'оңтүстік-шығыстан', 'оңтүстіктен', 'оңтүстік-батыстан', 'батыстан', 'солтүстік-батыстан'],
  en: ['from the north', 'from the north-east', 'from the east', 'from the south-east', 'from the south', 'from the south-west', 'from the west', 'from the north-west'],
};
const TO: typeof FROM = {
  ru: ['на север', 'на северо-восток', 'на восток', 'на юго-восток', 'на юг', 'на юго-запад', 'на запад', 'на северо-запад'],
  kk: ['солтүстікке', 'солтүстік-шығысқа', 'шығысқа', 'оңтүстік-шығысқа', 'оңтүстікке', 'оңтүстік-батысқа', 'батысқа', 'солтүстік-батысқа'],
  en: ['to the north', 'to the north-east', 'to the east', 'to the south-east', 'to the south', 'to the south-west', 'to the west', 'to the north-west'],
};
const IN: typeof FROM = {
  ru: ['на севере', 'на северо-востоке', 'на востоке', 'на юго-востоке', 'на юге', 'на юго-западе', 'на западе', 'на северо-западе'],
  kk: ['солтүстікте', 'солтүстік-шығыста', 'шығыста', 'оңтүстік-шығыста', 'оңтүстікте', 'оңтүстік-батыста', 'батыста', 'солтүстік-батыста'],
  en: ['in the north', 'in the north-east', 'in the east', 'in the south-east', 'in the south', 'in the south-west', 'in the west', 'in the north-west'],
};

export const passesDict = { kk, ru, en };

/** Where to: "to the north-east". */
export const TOWARDS = TO;
