import { describe, expect, it, vi } from 'vitest';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

import { lunarSea, missionIn, momentIn, readOnBody, readTrip, variants } from './body-read';

const NOW = new Date(2026, 11, 28, 15, 30).getTime();
const read = (s: string) => readOnBody(s, NOW);

describe('requests on the map of the Moon', () => {
  it.each([
    ['Покажи кратер Тихо', ['тихо']],
    ['Тихо кратерін көрсет', ['тихо']],
    ['Show the crater Tycho', ['tycho']],
    ['Море Спокойствия', ['Mare Tranquillitatis']],
    ['Тыныштық теңізін көрсет', ['Mare Tranquillitatis']],
    ['show the Sea of Tranquility', ['Mare Tranquillitatis']],
    ['покажи Море Дождей', ['Mare Imbrium']],
  ])('finds the name in %s', (text, places) => expect(read(text)).toMatchObject({ do: 'place', places, sure: true }));

  it.each([
    ['покажи температуру', 'temperature', []],
    ['Покажи ночную температуру', 'temperature', ['night']],
    ['Где признаки льда?', 'ice', []],
    ['Мұз белгілері қайда?', 'ice', []],
    ['show the geology', 'geology', []],
    ['карта титана', 'minerals', ['titanium']],
  ])('puts a layer on for %s', (text, group, kinds) => expect(read(text)).toMatchObject({ do: 'layers', on: true, lasting: false, list: [{ group, kinds }] }));
  it('switches layers for good', () => {
    expect(read('Включи геологию')).toMatchObject({ do: 'layers', on: true, lasting: true });
    expect(read('выключи температуру')).toMatchObject({ do: 'layers', on: false });
    for (const text of ['выключи слои', 'turn off the layers', 'қабаттарды өшір']) expect(read(text)).toEqual({ do: 'clear' });
  });

  it.each([
    ['Обратная сторона', 'far'], ['The far side', 'far'], ['Айдың арғы беті', 'far'],
    ['Южный полюс', 'south'], ['north pole', 'north'], ['Оңтүстік полюс', 'south'],
  ])('turns to %s', (text, side) => expect(read(text)).toEqual({ do: 'side', side }));

  it.each([
    ['Какая глубина кратера Коперник?', ['depth'], 'коперник'],
    ['How deep is Copernicus?', ['depth'], 'copernicus'],
    ['Диаметр и глубина: Тихо', ['diameter', 'depth'], 'тихо'],
    ['Какая температура днём и ночью: Тихо', ['temperature'], 'тихо'],
    ['а глубина?', ['depth'], null],
  ])('asks for numbers: %s', (text, facts, place) => expect(read(text)).toMatchObject({ do: 'fact', facts, place }));

  it('measures and compares', () => {
    expect(read('Расстояние от Тихо до Коперника')).toEqual({ do: 'distance', places: ['тихо', 'коперника'] });
    expect(read('Distance from Apollo 11 to Tycho')).toEqual({ do: 'distance', places: ['apollo-11', 'tycho'] });
    expect(read('Тихо мен Коперникті салыстыр')).toEqual({ do: 'compare', places: ['тихо', 'коперникті'] });
    expect(read('Самые глубокие кратеры')).toEqual({ do: 'rank', by: 'depth_m', class: 'crater', least: false });
    expect(read('Ең үлкен кратерлер')).toEqual({ do: 'rank', by: 'diameter_m', class: 'crater', least: false });
    expect(read('Самый старый кратер')).toMatchObject({ do: 'rank', by: null });
    expect(read('Сколько кратеров на карте?')).toEqual({ do: 'count', class: 'crater' });
  });

  it('knows the craft', () => {
    expect(read('Где сел Аполлон-11?')).toEqual({ do: 'mission', mission: { stem: 'apollo', number: 11 } });
    expect(missionIn('аполлон одиннадцать')).toEqual({ stem: 'apollo', number: 11 });
    expect(missionIn('Chang’e 4')).toEqual({ stem: 'change', number: 4 });
    expect(missionIn('температура на Луне 5 января')).toBeNull();
    expect(missionIn('кратер Аполлон')).toBeNull();
    expect(read('Все советские посадки')).toMatchObject({ do: 'missions', on: true, filter: { operators: ['USSR'] } });
    expect(read('Покажи высадки людей')).toMatchObject({ do: 'missions', filter: { crewed: true } });
    expect(read('Путь Лунохода')).toEqual({ do: 'tracks', on: true, mission: { stem: 'lunokhod', number: null } });
    expect(read('Аполлон-17 жолын көрсет')).toEqual({ do: 'tracks', on: true, mission: { stem: 'apollo', number: 17 } });
  });

  it('reads the light and its moment', () => {
    expect(read('Как освещён Тихо 5 января')).toEqual({ do: 'light', place: 'тихо', at: new Date(2027, 0, 5, 12).getTime(), now: false });
    expect(read('How is Copernicus lit now?')).toMatchObject({ do: 'light', place: 'copernicus', at: null, now: true });
    expect(read('Тихо кратерінде күн қашан шығады?')).toMatchObject({ do: 'light', place: 'тихо' });
    expect(momentIn('20 июля 1969', NOW)).toBe(new Date(1969, 6, 20, 12).getTime());
    expect(momentIn('завтра в 9:15', NOW)).toBe(new Date(2026, 11, 29, 9, 15).getTime());
    expect(momentIn('31.02.2027', NOW)).toBeNull();
    expect(read('Когда полнолуние?')).toEqual({ do: 'when', what: 'full' });
  });

  it('flies, looks at the Earth and puts things back', () => {
    expect(read('Пролети над кратером Коперник')).toEqual({ do: 'flight', place: 'коперник', round: false });
    expect(read('Вид на Землю из Моря Спокойствия')).toEqual({ do: 'earth', place: 'Mare Tranquillitatis' });
    expect(read('Рельеф вдвое выше')).toEqual({ do: 'heights', times: 2 });
    expect(read('Плоская карта')).toEqual({ do: 'flat', flat: true });
    expect(read('Верни как было')).toEqual({ do: 'reset' });
  });

  it('does not offer what is of the Earth', () => {
    for (const text of ['Найди кафе', 'Покажи самолёты', 'where is traffic', 'мейрамхана тап']) expect(read(text)).toMatchObject({ do: 'earthly' });
    expect(read('Погода')).toEqual({ do: 'weather-none' });
    expect(read('погода в Астане')).toEqual({ do: 'weather', place: 'астане' });
  });

  it('leaves questions to the encyclopedia', () => {
    for (const text of ['Почему Луна не падает на Землю?', 'Кто первым открыл кратеры?']) expect(read(text)?.do ?? null).not.toBe('place');
  });
});

describe('from one world to another', () => {
  it.each(['Вернись на Землю', 'на Землю', 'Go back to Earth', 'Жерге қайт'])('%s', (text) => expect(readTrip(text, 'moon', true)).toEqual({ to: null, then: '' }));
  it.each(['Покажи Луну', 'show me the Moon', 'Айға ұш'])('%s', (text) => expect(readTrip(text, null, true)).toEqual({ to: 'moon', then: '' }));
  it('takes the request along', () => {
    expect(readTrip('покажи температуру на Луне', null, true)).toEqual({ to: 'moon', then: 'покажи температуру' });
    expect(readTrip('Покажи кратер Тихо', null, true)).toEqual({ to: 'moon', then: 'Покажи кратер Тихо', if: 'тихо' });
    expect(readTrip('покажи погоду в Риме на Земле', 'moon', true)).toEqual({ to: null, then: 'покажи погоду в Риме' });
  });
  it('stays where it is otherwise', () => {
    for (const text of ['Почему Луна красная?', 'Первый человек на Луне', 'покажи Астану', 'Покажи землетрясения']) expect(readTrip(text, null, true)).toBeNull();
    expect(readTrip('Покажи Луну', null, false)).toBeNull();
    expect(readTrip('Вид на Землю', 'moon', true)).toBeNull();
  });
});

it('knows the seas and the forms of a name', () => {
  expect(lunarSea('покажи Море Ясности')).toBe('Mare Serenitatis');
  expect(lunarSea('покажи Чёрное море')).toBeNull();
  expect(variants('коперника')).toContain('коперник');
});
