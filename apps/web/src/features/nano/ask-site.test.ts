import { describe, expect, it } from 'vitest';
import requests from './requests.json';
import { readSiteText, type SiteAsk } from './site-words';

describe('requests for a place to open something at', () => {
  it.each<[string, SiteAsk]>([
    ['где открыть аптеку в Алматы?', { kind: 'pharmacy', town: 'Алматы', lack: false }],
    ['Где лучше поставить кофейню в Астане', { kind: 'coffee', town: 'Астане', lack: false }],
    ['где не хватает школ в Шымкенте', { kind: 'school', town: 'Шымкенте', lack: true }],
    ['Где в Алматы лучше всего открыть новый продуктовый магазин', { kind: 'grocery', town: 'Алматы', lack: false }],
    ['Подбери место для фитнес-клуба в Берлине', { kind: 'gym', town: 'Берлине', lack: false }],
    ['Лучшее место под магазин цветов в Нижнем Новгороде', { kind: 'flowers', town: 'Нижнем Новгороде', lack: false }],
    ['В каких районах Астаны мало детских садов?', { kind: 'kindergarten', town: 'Астаны', lack: true }],
    ['Где построить школу?', { kind: 'school', town: null, lack: false }],
    ['где открыть зоопарк', { kind: null, town: null, lack: false }],
    ['Алматыда дәріхананы қай жерде ашқан дұрыс?', { kind: 'pharmacy', town: 'Алматыда', lack: false }],
    ['Астанада кофехананы қайда ашсам болады?', { kind: 'coffee', town: 'Астанада', lack: false }],
    ['Шымкентте мектеп қай жерде жетіспейді?', { kind: 'school', town: 'Шымкентте', lack: true }],
    ['Where should I open a pharmacy in Berlin?', { kind: 'pharmacy', town: 'Berlin', lack: false }],
    ['Best place for a coffee shop in Tokyo', { kind: 'coffee', town: 'Tokyo', lack: false }],
    ['Where are there not enough schools in Shymkent?', { kind: 'school', town: 'Shymkent', lack: true }],
    ['где открыть новую аптеку в Новом Уренгое', { kind: 'pharmacy', town: 'Новом Уренгое', lack: false }],
    ['Where to put an EV charging station in New York', { kind: 'charging', town: 'New York', lack: false }],
  ])('%s', (text, want) => expect(readSiteText(text)).toEqual(want));

  it('leaves other requests to the others', () => {
    const others = [
      'Где находится аптека?', 'Покажи аптеки в Алматы', 'Сколько школ в Шымкенте?', 'Где горит лес', 'Где поставить палатку', 'где лучше отдыхать летом', 'Открой карту Алматы', 'Лучшее место для наблюдения за звёздами',
      'Где мало дождей', 'Where is the best coffee in Rome?', 'Where to go in Almaty', 'объедь все аптеки в Алматы', 'Қай жерде өрт бар?', 'Топ-5 филиалов по выручке', 'где филиалы, у которых мало выручки', 'Где построили самую высокую башню',
    ];
    for (const text of [...others, ...requests.map((r) => r.text)]) expect([text, readSiteText(text)]).toEqual([text, null]);
  });
});
