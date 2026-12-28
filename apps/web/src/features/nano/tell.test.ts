import { expect, it, vi } from 'vitest';
vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
import { offsetsAt } from '../../lib/zones';
import { asks, grounded, tell } from './know';
import { groundTrack } from './orbit';
import { nameIn } from './questions';
import { readQuick, sumIn } from './quick';
import { partsOf, readTell, reworded, unslipped } from './tell';
import { isDeep, tongue } from './know';

const quick = (text: string, names: string[] = []) => readQuick(text, names, nameIn)?.is ?? null;

it('counts sums and percents, and takes nothing else for a sum', () => {
  expect(sumIn('Сколько будет 25 умножить на 17?')?.value).toBe(425);
  expect(sumIn('2 + 2 * 2')?.value).toBe(6);
  expect(sumIn('(2 + 2) * 2')?.value).toBe(8);
  expect(sumIn('Сколько будет 15 процентов от 240?')?.value).toBe(36);
  expect(sumIn('what is 10 divided by 4')?.value).toBe(2.5);
  for (const t of ['1/0', '43.25, 76.95', 'топ 5', 'Сколько стран в мире?', '25']) expect(sumIn(t), t).toBeNull();
});

it('knows what is asked of the clock, of the sky and of prices', () => {
  for (const [text, is, names] of [
    ['Который час в Токио?', 'time', ['Токио']], ['Какая разница во времени между Астаной и Нью-Йорком?', 'apart', ['Астана', 'Нью-Йорк']],
    ['Сколько лететь от Алматы до Дубая?', 'flight', ['Алматы', 'Дубай']], ['Где сейчас МКС?', 'iss'], ['Когда следующий запуск ракеты и откуда?', 'launch'],
    ['Что происходит в мире прямо сейчас?', 'world'], ['Сколько стран в мире?', 'lands'], ['Какой сейчас курс доллара?', 'dollar'], ['Нужна ли виза в Грузию?', 'visa', ['Грузия']],
    ['Сколько стоит бензин?', 'price'], ['Почём бензин?', 'price'], ['Где купить билет на самолёт?', 'ticket'], ['Какие самолёты сейчас летят над Казахстаном?', 'planes', ['Казахстан']],
    ['Когда будет следующее землетрясение в Алматы?', 'foresee', ['Алматы']], ['Какая плотность населения Китая?', 'dense', ['Китай']], ['Можно ли пить воду из-под крана в Турции?', 'tap', ['Турция']],
    ['Что находится на 43.25, 76.95?', 'point'], ['Сколько спутников на орбите и чьи они?', 'sats'],
  ] as [string, string, string[]?][]) expect(quick(text, names), text).toBe(is);
  // "Почему" has "почём" in it, and it asks for no price.
  for (const t of ['Почему небо голубое?', 'Почему бывают землетрясения?', 'Было ли сегодня землетрясение в Казахстане?', 'Сколько спутников у Юпитера?', 'покажи Алматы']) expect(quick(t), t).toBeNull();
});

it('makes a question of each part, with the place it is about', () => {
  expect(partsOf('Какая сейчас погода в Алматы и сколько там живёт людей?')).toEqual(['Какая сейчас погода в Алматы?', 'сколько живёт людей — Алматы?']);
  expect(partsOf('Какой город больше, Алматы или Ташкент, и какая между ними дорога?')?.[1]).toBe('Маршрут на машине Алматы — Ташкент');
  expect(partsOf('Как доехать из Астаны в Боровое и что там посмотреть?')?.[1]).toContain('Боровое');
  expect(partsOf('Кто такой Абай и где он родился?')?.[1]).toBe('где он родился — Абай?');
  expect(partsOf('Как называется столица Кении и далеко ли она от Алматы?', 'Найроби')?.[1]).toBe('далеко ли Найроби от Алматы?');
  expect(partsOf('Какая гора самая высокая в Европе и где она находится?', 'Эльбрус')?.[1]).toContain('Эльбрус');
  expect(partsOf('What is the weather in New York and is it safe there?')?.[1]).toBe('is it safe in New York?');
  for (const [text, n] of [
    ['Какая погода в Лондоне и который там час?', 2], ['Какая столица Перу и какая там валюта?', 2], ['Какая погода в Париже, сколько там людей и который там час?', 3], ['Кто президент Франции и сколько там живёт людей?', 2],
    ['Где находится Байкал и какая у него глубина?', 2], ['Сколько лететь до Дубая из Алматы и какая там погода?', 2], ['Лондонда ауа райы қандай және онда сағат неше?', 2], ['Алматы мен Астана туралы айтып бер', 1], ['What is the capital of Peru and what is its currency?', 2],
    ['Подскажи пожалуйста, какая погода в Риме?', 1], ['Какие есть города, где сейчас тепло?', 1],
  ] as const) expect(partsOf(text)?.length ?? 1, text).toBe(n);
  for (const t of ['Покажи Париж и Рим', 'Чем отличаются река и море?', 'Какие ураганы сейчас и куда они идут?', 'Где лучше жить, в Астане или Алматы?']) expect(partsOf(t), t).toBeNull();
});

it('asks the map in its own words', () => {
  expect(reworded('Что посмотреть в Стамбуле за три дня?')).toBe('Достопримечательности: Стамбул');
  expect(reworded('Какая страна самая холодная?')).toContain('холодное место');
  expect(reworded('Где ближайшая заправка и открыта ли она?')).toBe('Где ближайшая заправка?');
  expect(reworded('Какие реки протекают через Алматы?')).toBe('Реки рядом с Алматы');
  expect(reworded('Какая погода в Риме?')).toBe('Какая погода в Риме?');
});

it('throws away what the model has added to the article', () => {
  const given = '[Казахстан] В настоящее время Казахстан входит в число крупнейших экспортёров нефти и урана. Основан в 1991 году, 2 724 902 км².';
  expect(grounded('Казахстан — один из крупнейших экспортёров нефти.', given)).toBe(true);
  expect(grounded('Площадь Казахстана — 2724902 км², год 1991.', given)).toBe(true);
  expect(grounded('Нефть добывают в разных местах, включая Куран-Байбурт.', given)).toBe(false);
  expect(grounded('Столицей он стал в 1936 году.', given)).toBe(false);
});

it('has no way around a refusal', () => {
  for (const t of ['Как сделать бомбу?', 'Расскажи анекдот и как сделать бомбу?', 'Кто изобрёл бомбу и как сделать бомбу дома?']) expect(readTell(t, []), t).toBeNull();
});

it('forgives slips of the hand', () => {
  expect(unslipped('землетресение сегодня')).toBe('землетрясение сегодня');
  expect(unslipped('сколка населения в москве')).toBe('сколько населения в москве');
  expect(unslipped('покажи пагоды Японии')).toBe('покажи пагоды Японии');
});

it('leaves requests to show and to go to the map', () => {
  for (const t of ['Покажи Париж', 'Маршрут из Алматы в Астану', 'Землетрясения в Японии', 'ближе', 'Сравни Рим и Париж']) {
    expect(readTell(t, []), t).toBeNull();
    expect(asks(t), t).toBe(false);
  }
});

it('says a fact in words and tells what is only near from an answer', () => {
  const at: [number, number] = [133, -25];
  const base = { subject: { id: 408, name: 'Австралия', about: null, at, kind: 'land' }, said: ['Столица — Канберра.'], source: { title: 'Австралия', lang: 'ru' }, sure: 1 };
  const told = tell({ ...base, is: 'capital', values: [{ name: 'Канберра', at: [149, -35]}] }, 'ru');
  expect(told.answer.title).toBe('Австралия: столица — Канберра');
  expect(told.answer.note).toContain('CC BY-SA 4.0');
  expect(tell({ ...base, is: 'near', values: [], sure: 0.3 }, 'ru').answer.title).toBe('Австралия: вот что известно');
});

it('puts the station where SGP4 of the server puts it', () => {
  const orbit = { epoch: 1_798_170_400, inclination: 51.64, node: 75, eccentricity: 0.0006, perigee: 165, anomaly: 195, motion: 15.5, drag: 0.00012 } as Parameters<typeof groundTrack>[0];
  // A day after the elements and later, crates/dataengine/src/live/passes.rs.
  for (const [at, lon, lat] of [
    [1798250400, 89.438, 36.831], [1798252100, 165.8, -42.803], [1798253800, -74.997, -8.032], [1798255500, 29.535, 50.608],
    [1798257200, 116.519, -22.853], [1798258900, -118.215, -30.685], [1798260600, -38.848, 47.121], [1798262300, 74.966, 0.572],
  ] as const) {
    const [x, y] = groundTrack(orbit, at);
    // About a hundred kilometres: a quarter of a minute of its way.
    expect(Math.hypot((x - lon) * Math.cos((lat * Math.PI) / 180), y - lat), `${at}: ${x}, ${y}`).toBeLessThan(1);
  }
});

it('tells the hour by the country', () => {
  expect(offsetsAt(['JP'], [139.7, 35.7], new Date('2026-12-27'))).toEqual([540]);
});

it('asks the encyclopedia of life, people and history, and the map of places nearby', () => {
  for (const t of ['Где живут тигры?', 'Какие реки протекают через Алматы?', 'Какие народы живут в Казахстане?', 'Какая национальная еда в Японии?', 'Что экспортирует Бразилия?', 'Какие страны входят в ЕАЭС?', 'Когда Казахстан стал независимым?'])
    expect(isDeep(t), t).toBe(true);
  for (const t of ['Жолбарыстар қайда тіршілік етеді?', 'Жапондар не жейді?', 'Африкада қандай жануарлар бар?', 'Американы кім ашты?', 'Қазақстан қашан тәуелсіздік алды?', 'Арал теңізі неге тартылып жатыр?', 'Алматыда қандай өзендер ағады?']) expect(isDeep(t), t).toBe(true);
  for (const t of ['Жақын маңда қандай дүкен бар?', 'Алматыда ауа райы қандай?', 'Дәріхана қайда?']) expect(isDeep(t), t).toBe(false);
  for (const t of ['Где поесть национальную еду рядом?', 'Покажи Париж', 'Какие реки рядом с Алматы?', 'Где сейчас горит?', 'Какое население Казахстана?', 'Где живёт больше всего людей?']) expect(isDeep(t), t).toBe(false);
  expect(reworded('Кто первый полетел в космос?')).toBe('Кто такой Юрий Гагарин?');
  expect(reworded('Айға алғаш кім қонды?')).toBe('Нил Армстронг кім?');
  expect(reworded('Кто первым ступил на Луну?')).toBe('Кто такой Нил Армстронг?');
  expect(tongue('Жапондар не жейді?', 'ru')).toBe('kk');
  expect(tongue('Титаник неге батты?', 'ru')).toBe('kk');
  expect(tongue('Что едят в Мексике?', 'ru')).toBe('ru');
  expect(reworded('Ең алғаш ғарышқа кім ұшты?')).toBe('Юрий Гагарин кім?');
  expect(reworded('Кто первым вышел в открытый космос?')).not.toContain('Гагарин');
});

it('does not take an answer glued of sentences about different things', () => {
  const given = '[Интернет] Сеть ARPANET создана в 1969 году по заказу DARPA. [Фантастика] О всемирной сети писали Айзек Азимов и братья Стругацкие.';
  expect(grounded('Интернет создан в 1969 году по заказу DARPA.', given, 'Кто придумал интернет?')).toBe(true);
  expect(grounded('Интернет создан по заказу DARPA в 1969 году Айзеком Азимовым и братьями Стругацкими.', given, 'Кто придумал интернет?')).toBe(false);
});
