import { describe, expect, it, vi } from 'vitest';
import { readRoadText } from './road-words';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const R = { kind: 'route' };
describe('requests about the way', () => {
  it.each<[string, object]>([
    ['маршрут пешком из Алматы в Талгар', { ...R, from: 'Алматы', to: 'Талгар', profile: 'foot' }],
    ['Как дойти пешком от Абая 10 до Сатпаева 22', { ...R, from: 'Абая 10', to: 'Сатпаева 22', profile: 'foot' }],
    ['на грузовике из Алматы в Астану', { ...R, from: 'Алматы', to: 'Астану', profile: 'truck' }],
    ['на велосипеде от Талгара до Есика', { ...R, from: 'Талгара', to: 'Есика', profile: 'bicycle' }],
    ['Алматыдан Талғарға жаяу жол көрсет', { ...R, from: 'Алматы', to: 'Талғар', profile: 'foot' }],
    ['walking route from Almaty to Talgar', { ...R, from: 'Almaty', to: 'Talgar', profile: 'foot' }],
    ['by truck from Berlin to Munich', { ...R, from: 'Berlin', to: 'Munich', profile: 'truck' }],
    ['маршрут из Алматы в Астану без платных дорог и без грунтовок', { ...R, from: 'Алматы', to: 'Астану', avoid: ['toll', 'unpaved'] }],
    ['Из Алматы в Конаев без платных дорог', { ...R, from: 'Алматы', to: 'Конаев', avoid: ['toll'] }],
    ['Алматыдан Астанаға ақылы жолсыз', { ...R, from: 'Алматы', to: 'Астана', avoid: ['toll'] }],
    ['route from Almaty to Astana avoiding tolls', { ...R, from: 'Almaty', to: 'Astana', avoid: ['toll'] }],
    ['drive from Almaty to Astana without dirt roads', { ...R, from: 'Almaty', to: 'Astana', avoid: ['unpaved'] }],
    ['маршрут из Алматы в Конаев, заедь в Талгар', { ...R, from: 'Алматы', to: 'Конаев', via: ['Талгар'] }],
    ['маршрут из Алматы в Конаев через Талгар и Есик', { ...R, from: 'Алматы', to: 'Конаев', via: ['Талгар', 'Есик'] }],
    ['Алматыдан Қонаевқа Талғар арқылы жол сал', { ...R, from: 'Алматы', to: 'Қонаев', via: ['Талғар'] }],
    ['route from Almaty to Konaev via Talgar', { ...R, from: 'Almaty', to: 'Konaev', via: ['Talgar'] }],
    ['во сколько выехать из Алматы, чтобы быть в Астане завтра к 18:00, с погодой по пути', { ...R, from: 'Алматы', to: 'Астане', by: { at: 1080, ahead: 1 }, weather: true }],
    ['во сколько выехать из Алматы в Талгар, чтобы быть к 9:00', { ...R, from: 'Алматы', to: 'Талгар', by: { at: 540, ahead: null } }],
    ['Когда выехать из Алматы, чтобы быть в Талгаре к 9 утра завтра?', { ...R, from: 'Алматы', to: 'Талгаре', by: { at: 540, ahead: 1 } }],
    ['Во сколько выйти из Алматы в Талгар, чтобы быть к девяти', { ...R, from: 'Алматы', to: 'Талгар', by: { at: 540, ahead: null } }],
    ['Алматыдан Талғарға сағат 9-ға жету үшін қашан шығу керек', { ...R, from: 'Алматы', to: 'Талғар', by: { at: 540, ahead: null } }],
    ['when should I leave Almaty to be in Talgar by 9 am', { ...R, from: 'Almaty', to: 'Talgar', by: { at: 540, ahead: null } }],
    ['what time should I leave to get from Almaty to Talgar by 18:30', { ...R, from: 'Almaty', to: 'Talgar', by: { at: 1110, ahead: null } }],
    ['погода по пути из Алматы в Астану', { ...R, from: 'Алматы', to: 'Астану', weather: true }],
    ['Алматыдан Астанаға жол бойындағы ауа райы', { ...R, from: 'Алматы', to: 'Астана', weather: true }],
    ['weather along the way from Almaty to Astana', { ...R, from: 'Almaty', to: 'Astana', weather: true }],
    ['сколько бензина уйдёт из Алматы в Астану', { ...R, from: 'Алматы', to: 'Астану', cost: true }],
    ['Сколько стоит доехать из Алматы в Астану', { ...R, from: 'Алматы', to: 'Астану', cost: true }],
    ['how much fuel from Almaty to Astana', { ...R, from: 'Almaty', to: 'Astana', cost: true }],
    ['веди меня в Талгар', { ...R, to: 'Талгар', lead: true }],
    ['navigate me to Talgar', { ...R, to: 'Talgar', lead: true }],
    ['куда доеду за 30 минут', { kind: 'zone', from: null, minutes: [30], profile: null }],
    ['Куда я доеду из Алматы за 15, 30 и 45 минут на машине?', { kind: 'zone', from: 'Алматы', minutes: [15, 30, 45], profile: 'car' }],
    ['куда можно дойти за полчаса от Абая 10', { kind: 'zone', from: 'Абая 10', minutes: [30], profile: 'foot' }],
    ['30 минутта қайда жете аламын', { kind: 'zone', minutes: [30] }],
    ['Алматыдан 1 сағатта қайда баруға болады', { kind: 'zone', from: 'Алматы', minutes: [60] }],
    ['how far can I get in 30 minutes from Almaty', { kind: 'zone', from: 'Almaty', minutes: [30] }],
    ['where can I get on foot in 20 minutes', { kind: 'zone', from: null, minutes: [20], profile: 'foot' }],
    ['где нам встретиться, если один в Алматы, другой в Талгаре, а третий в Каскелене', { kind: 'meet', names: ['Алматы', 'Талгаре', 'Каскелене'] }],
    ['Где встретиться, чтобы всем было близко: Алматы, Талгар, Каскелен', { kind: 'meet', names: ['Алматы', 'Талгар', 'Каскелен'] }],
    ['where should we meet: Almaty, Talgar and Kaskelen', { kind: 'meet', names: ['Almaty', 'Talgar', 'Kaskelen'] }],
    ['Алматы, Талғар және Қаскелең: қай жерде кездескеніміз жақсы', { kind: 'meet' }],
    ['расход 8 литров, бензин по 250 тенге', { kind: 'fuel', litres: 8, price: 250, money: 'тенге' }],
    ['8,5 л на 100 км', { kind: 'fuel', litres: 8.5, price: null }],
  ])('%s', (text, want) => expect(readRoadText(text, false)).toMatchObject(want));

  it.each<[string, object]>([
    ['а пешком?', { profile: 'foot' }], ['на грузовике', { profile: 'truck' }], ['а на машине', { profile: 'car' }], ['без платных дорог', { avoid: ['toll'] }], ['заедь в Талгар', { via: ['Талгар'] }], ['Талғарға соғып өт', { via: ['Талғар'] }],
    ['stop in Talgar', { via: ['Talgar'] }], ['во сколько выехать, чтобы быть к 9:00', { by: { at: 540, ahead: null } }], ['какая погода по пути', { weather: true }], ['сколько уйдёт бензина', { cost: true }], ['on foot', { profile: 'foot' }], ['жаяу ше', { profile: 'foot' }],
  ])('of the way that is shown: %s', (text, want) => expect(readRoadText(text, true)).toMatchObject({ ...R, from: null, to: null, ...want }));

  it('leaves other requests to the others', () => {
    const others = [
      'Маршрут из Алматы в Астану', 'проложи маршрут алматы бишкек', 'Проложи маршрут Алматы — Талгар', 'на машине из Тбилиси в Батуми', 'сколько ехать от Москвы до Казани', 'Объедь Алматы, Талгар и Каскелен на грузовике', 'можно ли гулять пешком в Риме',
      'кафе в 10 минутах ходьбы', 'аптека рядом', 'погода в Алматы к вечеру', 'погода через 2 часа', 'что было 5 лет назад', 'куда поехать отдыхать в мае', 'где лучше жить', 'куда поехать за 3 дня', 'заедь на заправку по пути', 'где мои машины',
      'какая машина ближе к клиенту', 'безопасно ли ехать в Тунис', 'расскажи про Талгар', 'сколько людей живёт в 15 минутах', 'when should I walk the dog in London today', 'население в зоне 15 минут от Абая 10', 'пожары рядом с дорогой', 'какая дорога закрыта',
      'покажи Рим в 18:00', 'сравни Алматы и Астану', 'где открыть кофейню', 'сколько стоит квартира в Алматы', 'ближайшая больница', 'напомни в 9:00', 'покажи землетрясения без мелких',
    ];
    for (const text of others) expect([text, readRoadText(text, false)]).toEqual([text, null]);
  });
});
