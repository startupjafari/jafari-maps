import type { JafariMap } from '@jafari/maps';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { tellDict } from '../../i18n/nano-tell';
import { readStory } from './ask-story';
import REQUESTS from './requests.json';
import { aheadOf } from './show';
import { sampleOf, samplesOf } from './samples';
import type { Doing, Turn } from './turns';
import { aloud } from './voice-words';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
const told: string[] = [];
vi.mock('./story', () => ({
  themeStory: async (theme: string) => void told.push(`theme ${theme}`),
  placeStory: async (p: { name: string }) => void told.push(`place ${p.name}`),
  nameStory: async (name: string, any: boolean) => (told.push(`name ${name}${any ? '' : ' country'}`), true),
}));
beforeEach(() => void (told.length = 0));
afterEach(() => vi.restoreAllMocks());

const paris = { text: 'Париж', plan: { do: 'fly', places: ['Париж'], topic: null }, places: [{ name: 'Париж', at: [2.35, 48.85], class: 'city', bounds: null, land: null }], stops: [], answer: null } as Turn;
const run = async (text: string, last: Turn | null = null) => {
  const plans: unknown[] = [];
  const act = readStory(text, /[әғқңөұүһі]/i.test(text) ? 'kk' : /[а-я]/i.test(text) ? 'ru' : 'en', last);
  if (!act) return null;
  await act({ map: {} as JafariMap, text, run: async (p: unknown) => void plans.push(p) } as unknown as Doing);
  return told[0] ?? plans[0];
};

describe('what asks for a story', () => {
  it.each([
    ['сделай презентацию о Казахстане', 'name Казахстане'],
    ['Подготовь короткий рассказ про Японию', 'name Японию'],
    ['презентация Франция', 'name Франция'],
    ['Қазақстан туралы таныстырылым жаса', 'name Қазақстан'],
    ['Жапония туралы әңгіме құрастыр', 'name Жапония'],
    ['make a presentation about Kazakhstan', 'name Kazakhstan'],
    ['tell me the story of New Zealand', 'name New Zealand'],
    ['расскажи о Японии', 'name Японии country'],
    ['Расскажи мне про Бразилию', 'name Бразилию country'],
    ['Жапония туралы айтып бер', 'name Жапония country'],
    ['tell me about Japan', 'name Japan country'],
    ['расскажи о вулканах мира', 'theme volcanoes'],
    ['Расскажи про самые глубокие озёра мира', 'theme lakes'],
    ['сделай презентацию о вулканах', 'theme volcanoes'],
    ['презентация о горах планеты', 'theme summits'],
    ['әлем жанартаулары туралы айтып бер', 'theme volcanoes'],
    ['tell me about the volcanoes of the world', 'theme volcanoes'],
    ['make a presentation about UNESCO heritage', 'theme heritage'],
    ['презентация о землетрясениях мира', 'theme quakes'],
  ])('%s', async (text, what) => expect(await run(text)).toBe(what));

  it('volcanoes of one country are a show of their layer', async () => {
    expect(await run('сделай презентацию о вулканах Японии')).toEqual({ do: 'show', places: ['Японии'], topic: 'volcanoes' });
  });
  it('what was shown last', async () => {
    expect(await run('сделай презентацию об этом месте', paris)).toBe('place Париж');
    expect(readStory('сделай презентацию об этом', 'ru', null)).toBeNull();
  });
});

describe('what others read', () => {
  it.each(REQUESTS.map((r) => r.text))('%s', (text) => {
    for (const lang of ['ru', 'kk', 'en'] as const) expect(readStory(text, lang, paris)).toBeNull();
  });
  it.each([
    'расскажи анекдот', 'расскажи сказку', 'расскажи о вулканах', 'расскажи про землетрясения', 'tell me a joke', 'tell me a story', 'сделай отчёт о Казахстане', 'сделай отчёт об этом', 'покажи Казахстан', 'лети в Японию', 'экскурсия по Италии', 'что ты знаешь?',
    'сделай презентацию по моему файлу', 'презентация по таблице продаж', 'make a presentation of my file', 'как прошёл день на планете', 'покажи землетрясения за месяц', 'следи за пожарами в Казахстане', 'история землетрясений', 'сохрани видео', 'где построить склад в Алматы',
    'население Казахстана', 'сколько вулканов в Японии?', 'почему извергаются вулканы?', 'жаңартаулар неге атқылайды?', 'вулканы мира', 'озеро Балхаш', 'әлем елдері', 'show me Japan', 'compare Japan and Korea',
  ])('%s', (text) => {
    for (const lang of ['ru', 'kk', 'en'] as const) expect(readStory(text, lang, paris)).toBeNull();
  });
  it('examples', () => {
    for (const lang of ['ru', 'kk', 'en'] as const) for (const s of samplesOf(lang)) expect(sampleOf(s.text) && readStory(s.text, lang, null)).toBeNull();
  });
});

it('the next place is asked for as it will be seen, and from afar', () => {
  const all = aheadOf([{ center: [70, 50], zoom: 2.2, pitch: 0, bearing: 0, ms: 1 }, { center: [76.9, 43.2], zoom: 12.6, pitch: 48, bearing: -30, ms: 1 }, { center: [76.9, 43.2], zoom: 15, pitch: 64, bearing: 40, ms: 1 }]);
  expect(all[0]).toEqual({ center: [76.9, 43.2], zoom: 12.6, pitch: 48, bearing: -30 });
  expect(all[1]!.zoom).toBe(15);
  expect(all.map((c) => c.zoom)).toEqual([12.6, 15, 9.6, 6.6, 3.5999999999999996, 2.2]);
  expect(aheadOf([{ zoom: 1.7 }])).toEqual([{ zoom: 1.7 }, { zoom: 1.7 }]);
});

it('phrases of a story are said as a person would', () => {
  const nb = '\u00A0';
  expect(aloud(tellDict.ru.land(`20${nb}592${nb}571`, `2${nb}724${nb}902${nb}км²`), 'ru')).toBe('Население — примерно двадцать миллионов шестьсот тысяч человек, площадь — примерно два миллиона семьсот двадцать тысяч квадратных километров.');
  expect(aloud(tellDict.ru.weather(`−12${nb}°C`, `3${nb}м/с`), 'ru')).toBe('Сейчас по прогнозу минус двенадцать градусов, ветер три метра в секунду.');
  expect(aloud(tellDict.ru.height(`7${nb}010${nb}м`), 'ru')).toBe('Высота — семь тысяч десять метров над уровнем моря.');
  expect(aloud(tellDict.kk.land(`20${nb}592${nb}571`, `2${nb}724${nb}902${nb}км²`), 'kk')).toBe('Халқы — шамамен жиырма миллион алты жүз мың адам, аумағы — шамамен екі миллион жеті жүз жиырма мың шаршы километр.');
  expect(aloud(tellDict.en.height(`7,010${nb}m`), 'en')).toBe('It rises seven thousand ten metres above sea level.');
  expect(aloud(tellDict.ru.quakes('12', `M${nb}5,1`), 'ru')).toBe('Землетрясений за тридцать дней — двенадцать, самое сильное — магнитуда пять целых одна десятая.');
});
