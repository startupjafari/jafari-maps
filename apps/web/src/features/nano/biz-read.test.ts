import { expect, it } from 'vitest';
import { readBizText } from './biz-read';

const none = { net: null, town: null, km: null, minutes: null, roads: false };
const READ: [string, object][] = [
  ['Сравни адреса под аптеку: Абая 10; Сатпаева 22; Толе би 5', { do: 'compare', kind: 'pharmacy', places: ['Абая 10', 'Сатпаева 22', 'Толе би 5'] }],
  ['сравни адреса Абая 10, Сатпаева 22 и Толе би 5 под кофейню', { do: 'compare', kind: 'coffee', places: ['Абая 10', 'Сатпаева 22', 'Толе би 5'] }],
  ['Compare addresses for a pharmacy: Abay 10; Satpaev 22', { do: 'compare', kind: 'pharmacy', places: ['Abay 10', 'Satpaev 22'] }],
  ['Дәріханаға мекенжайларды салыстыр: Абай 10; Сәтбаев 22', { do: 'compare', kind: 'pharmacy', places: ['Абай 10', 'Сәтбаев 22'] }],
  ['Какие адреса лучше под кофейню?', { do: 'compare', places: [], kind: 'coffee' }],
  ['какой адрес лучше?', { do: 'compare', places: [], kind: null }],
  ['Зона охвата филиалов', { do: 'zones', ...none }],
  ['Сколько жителей в зоне охвата наших магазинов в радиусе 2 км', { do: 'zones', km: 2, net: null }],
  ['зона охвата филиалов за 10 минут на машине', { do: 'zones', minutes: 10, roads: true }],
  ['зона охвата Magnum в Алматы', { do: 'zones', net: 'Magnum', town: 'Алматы' }],
  ['Филиалдардың қамту аймағы', { do: 'zones', ...none }],
  ['catchment areas of our branches', { do: 'zones', net: null }],
  ['Где наши филиалы отнимают клиентов друг у друга', { do: 'overlap', net: null }],
  ['какие магазины пересекаются зонами в радиусе 800 м', { do: 'overlap', km: 0.8 }],
  ['Қай филиалдар бір-бірінің клиенттерін тартып алады', { do: 'overlap', net: null, town: null }],
  ['where do our branches take customers from each other', { do: 'overlap' }],
  ['Где у нас нет покрытия', { do: 'gaps', ...none }],
  ['где нет филиалов в Алматы', { do: 'gaps', town: 'Алматы' }],
  ['Алматыда филиалдарымыз жоқ жерлер', { do: 'gaps', town: 'Алматы' }],
  ['where do we have no stores in Almaty', { do: 'gaps', town: 'Almaty' }],
  ['Карта конкурентов: Magnum в Алматы', { do: 'rivals', net: 'Magnum', town: 'Алматы' }],
  ['покажи сеть «Европа фарма» в Астане', { do: 'rivals', net: 'Европа фарма', town: 'Астане' }],
  ['Покажи конкурентов кофейни в Алматы', { do: 'rivals', net: null, kind: 'coffee', town: 'Алматы' }],
  ['Magnum желісін Алматыда көрсет', { do: 'rivals', net: 'Magnum', town: 'Алматы' }],
  ['show the Magnum chain in Almaty', { do: 'rivals', net: 'Magnum', town: 'Almaty' }],
  ['Подели территорию между тремя менеджерами', { do: 'split', into: 3, by: 'points' }],
  ['раздели филиалы на 4 менеджера поровну по жителям', { do: 'split', into: 4, by: 'people', town: null }],
  ['Аумақты 5 менеджерге тұрғындар саны бойынша тең бөл', { do: 'split', into: 5, by: 'people' }],
  ['split Almaty into 4 sales territories by population', { do: 'split', into: 4, by: 'people', town: 'Almaty' }],
  ['Раздели Алматы на 4 менеджера поровну по жителям', { do: 'split', into: 4, by: 'people', town: 'Алматы' }],
  ['где Magnum магазины отнимают клиентов друг у друга в Алматы', { do: 'overlap', net: 'Magnum', town: 'Алматы' }],
  ['Где поставить склад для всех филиалов', { do: 'depot', ...none }],
  ['Барлық филиалға қойманы қайда салу керек', { do: 'depot' }],
  ['where should we put a warehouse for all our stores', { do: 'depot' }],
  ['Что будет, если закрыть филиал «Сункар»', { do: 'close', which: 'Сункар' }],
  ['что будет если закрыть филиал на Абая 10?', { do: 'close', which: 'Абая 10' }],
  ['кто останется без магазина, если мы его закроем', { do: 'close', which: null }],
  ['Сұңқар филиалын жапсақ не болады', { do: 'close', which: 'Сұңқар' }],
  ['what happens if we close the store Central', { do: 'close', which: 'Central' }],
  ['Продажи по районам и на жителя', { do: 'sales' }],
  ['выручка на одного жителя', { do: 'sales' }],
  ['Аудандар бойынша сату', { do: 'sales' }],
  ['sales per capita by district', { do: 'sales' }],
];
it.each(READ)('%s', (text, want) => expect(readBizText(text)).toMatchObject(want));

const OTHERS = [
  'топ-5 филиалов по выручке', 'покажи филиалы в Алматы', 'сколько филиалов в Астане', 'какие филиалы рядом с пожарами?', 'какие филиалы в зоне урагана?', 'объедь все филиалы в Алматы', 'Где открыть аптеку в Алматы', 'филиалы с выручкой ниже плана',
  'Сравни Алматы и Астану', 'сравни погоду в Алматы и Астане', 'какие места посетить', 'покажи аптеки', 'какие магазины закрыты сейчас', 'когда закрывается Magnum', 'какие дороги закрыты', 'покажи сеть дорог', 'карта метро Лондона', 'покажи все вулканы',
  'что накроет вышка 45 метров в Талгаре', 'зона покрытия антенны', 'раздели экран', 'раздели карту', 'следи за моими филиалами', 'покажи склады', 'сводка по моим филиалам', 'сделай презентацию по моему файлу', 'средняя выручка по регионам', 'сумма продаж',
  'сколько жителей в Алматы', 'население по районам', 'покрытие снегом', 'покажи снежный покров', 'where is the nearest shop', 'show my branches', 'compare Almaty and Astana', 'which shops are open now', 'top 5 branches by revenue', 'close the panel', 'закрой панель', 'закрыть',
  'дүкендер қайда', 'Алматы мен Астананы салыстыр', 'табысы жоспардан төмен филиалдар', 'не нравится место', 'какая территория больше', 'пересекает ли река город', 'где нет дождя', 'где нет света', 'где нет интернета',
];
it.each(OTHERS)('not of branches: %s', (text) => expect(readBizText(text)).toBeNull());
