import type { Language } from '@jafari/maps';
import { plural } from './plural';

const ruDays = (n: number) => plural('ru', n, { one: 'день', few: 'дня', many: 'дней', other: 'дня' });
const ru = {
  days: ruDays,
  title: { earthquake: (when: string, where: string) => `Землетрясения за ${when}${where}`, fire: (when: string, where: string) => `Пожары и тепловые аномалии за ${when}${where}` },
  /** What was asked for and what there is. */
  fewer: (is: string, asked: string) => `В данных ${is}, а не ${asked}: показываю то, что есть.`,
  cut: 'Событий больше, чем можно показать сразу: здесь самые новые.',
  strongest: { earthquake: (m: string, where: string) => `Самое сильное — ${m}, ${where}.`, fire: (p: string, where: string) => `Самое мощное — ${p}, ${where}.` },
  notFires: 'Тепловая аномалия — не всегда пожар: спутник видит и заводы, и факелы.',
  none: { earthquake: 'Землетрясений не отмечено', fire: 'Тепловых аномалий не отмечено' },
  noneText: (when: string) => `За ${when} в данных нет ни одного такого события.`,
  noStorms: { title: 'Сейчас ураганов нет', text: 'Карта получает пути ураганов, пока они идут, и не хранит прошлые. Когда появится новый, я покажу его путь и прогноз.' },
  storms: { title: 'Пути ураганов', text: 'Сплошная линия — пройденный путь, дальше — прогноз.' },
  count: { earthquake: 'Землетрясений', fire: 'Тепловых аномалий' },
  best: 'Самое сильное',
  time: 'Время',
  play: 'Показать по порядку',
  pause: 'Пауза',
  restart: 'С начала',
  speed: 'Скорость',
  times: (n: number) => `×${n}`,
};
export type HistoryDict = typeof ru;
const kkDays = (n: number) => `${n}\u00A0күн`;
const kk: HistoryDict = {
  days: kkDays,
  title: { earthquake: (when, where) => `Жер сілкіністері: ${when}${where}`, fire: (when, where) => `Өрттер мен жылу аномалиялары: ${when}${where}` },
  fewer: (is, asked) => `Деректерде ${asked} емес, ${is} бар: барын көрсетемін.`,
  cut: 'Оқиғалар бірден көрсетуге болатыннан көп: мұнда ең жаңалары.',
  strongest: { earthquake: (m, where) => `Ең күштісі — ${m}, ${where}.`, fire: (p, where) => `Ең қуаттысы — ${p}, ${where}.` },
  notFires: 'Жылу аномалиясы әрдайым өрт емес: спутник зауыттар мен алауларды да көреді.',
  none: { earthquake: 'Жер сілкінісі тіркелмеген', fire: 'Жылу аномалиясы тіркелмеген' },
  noneText: (when) => `Деректерде ${when} ішінде мұндай бірде-бір оқиға жоқ.`,
  noStorms: { title: 'Қазір дауыл жоқ', text: 'Карта дауылдардың жолын олар жүріп жатқанда ғана алады, бұрынғыларын сақтамайды. Жаңасы пайда болса, жолы мен болжамын көрсетемін.' },
  storms: { title: 'Дауылдардың жолы', text: 'Тұтас сызық — жүріп өткен жолы, одан әрі — болжам.' },
  count: { earthquake: 'Жер сілкінісі', fire: 'Жылу аномалиясы' },
  best: 'Ең күштісі',
  time: 'Уақыт',
  play: 'Ретімен көрсету',
  pause: 'Кідірту',
  restart: 'Басынан',
  speed: 'Жылдамдық',
  times: (n) => `×${n}`,
};
const enDays = (n: number) => plural('en', n, { one: 'day', other: 'days' });
const en: HistoryDict = {
  days: enDays,
  title: { earthquake: (when, where) => `Earthquakes of ${when}${where}`, fire: (when, where) => `Fires and thermal anomalies of ${when}${where}` },
  fewer: (is, asked) => `The data have ${is}, not ${asked}: here is what there is.`,
  cut: 'There are more events than can be shown at once: these are the newest.',
  strongest: { earthquake: (m, where) => `The strongest: ${m}, ${where}.`, fire: (p, where) => `The most powerful: ${p}, ${where}.` },
  notFires: 'A thermal anomaly is not always a fire: the satellite sees factories and gas flares as well.',
  none: { earthquake: 'No earthquakes were recorded', fire: 'No thermal anomalies were recorded' },
  noneText: (when) => `The data have no such event in ${when}.`,
  noStorms: { title: 'There are no hurricanes now', text: 'The map gets the paths of hurricanes while they move and does not keep the past ones. When a new one forms, I will show its path and forecast.' },
  storms: { title: 'Paths of hurricanes', text: 'The solid line is where they have been, then comes the forecast.' },
  count: { earthquake: 'Earthquakes', fire: 'Thermal anomalies' },
  best: 'The strongest',
  time: 'Time',
  play: 'Show in order',
  pause: 'Pause',
  restart: 'From the start',
  speed: 'Speed',
  times: (n) => `×${n}`,
};
export const historyDict: Record<Language, HistoryDict> = { ru, kk, en };
