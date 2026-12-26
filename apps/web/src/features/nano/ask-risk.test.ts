import { describe, expect, it, vi } from 'vitest';
import { entryText } from '../command/drill-text';
import { readDrills, readEntries } from '../command/duty';
import type { LngLat } from '@jafari/maps';
import { riskDict } from '../../i18n/nano-risk';
import { drift, flood, largeWater, plume, strips, windAt } from './risk-geo';
import { readRiskText } from './risk-read';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const said: [string, object][] = [
  ['Что случилось рядом за сутки?', { is: 'news', where: null, days: 1 }],
  ['что произошло рядом с Алматы за неделю', { is: 'news', where: 'Алматы', days: 7 }],
  ['Алматы маңында соңғы тәулікте не болды?', { is: 'news', where: 'Алматы', days: 1 }],
  ['What happened near Almaty in the last 24 hours?', { is: 'news', where: 'Almaty' }],
  ['Кто попадает в зону пожара?', { is: 'who', kind: 'fire', where: null }],
  ['сколько людей, школ и больниц в зоне землетрясения, радиус 30 км', { is: 'who', kind: 'earthquake', km: 30 }],
  ['Кто в зоне пожара у Усть-Каменогорска', { is: 'who', kind: 'fire', where: 'Усть-Каменогорск' }],
  ['Өрт аймағында кім бар?', { is: 'who', kind: 'fire' }],
  ['who is in the zone of the earthquake', { is: 'who', kind: 'earthquake' }],
  ['Куда понесёт дым?', { is: 'smoke', where: null }],
  ['куда снесёт дым от пожара в Риддере', { is: 'smoke', where: 'Риддер' }],
  ['Түтін қайда барады', { is: 'smoke' }],
  ['Where will the smoke go from Almaty?', { is: 'smoke', where: 'Almaty' }],
  ['Что затопит при подъёме воды на 3 метра в Атырау?', { is: 'flood', rise: 3, where: 'Атырау' }],
  ['Атырауда су 2 м көтерілсе, қай жерді су басады?', { is: 'flood', rise: 2, where: 'Атырау' }],
  ['what floods if the water rises by 2.5 m in Atyrau', { is: 'flood', rise: 2.5, where: 'Atyrau' }],
  ['ближайшие больницы, пожарные и укрытия', { is: 'help', where: null }],
  ['где ближайшее убежище в Астане', { is: 'help', where: 'Астана' }],
  ['Алматыда жақын панажай қайда', { is: 'help', where: 'Алматы' }],
  ['nearest hospitals and fire stations in Almaty', { is: 'help', where: 'Almaty' }],
  ['План эвакуации из Риддера в Усть-Каменогорск в объезд пожара', { is: 'leave', where: 'Риддер', to: 'Усть-Каменогорск', kind: 'fire' }],
  ['план эвакуации из Алматы', { is: 'leave', where: 'Алматы', to: null }],
  ['evacuation plan from Almaty to Taldykorgan', { is: 'leave', where: 'Almaty', to: 'Taldykorgan' }],
  ['Присылай предупреждения в Telegram', { is: 'channels' }],
  ['Ескертулерді поштаға жібер', { is: 'channels' }],
  ['send alerts by email', { is: 'channels' }],
  ['Покажи дежурный журнал', { is: 'journal' }],
  ['кто принял тревогу?', { is: 'journal' }],
  ['кезекші журналын көрсет', { is: 'journal' }],
  ['show the duty log', { is: 'journal' }],
  ['Запиши в журнал: выехал наряд, 12:30', { is: 'note', text: 'выехал наряд, 12:30' }],
  ['Журналға жаз: топ шықты', { is: 'note', text: 'топ шықты' }],
  ['Write in the duty log: the crew has left', { is: 'note', text: 'the crew has left' }],
  ['Начни учебную тревогу: землетрясение 6 баллов в Алматы', { is: 'drill', kind: 'earthquake', magnitude: 6, where: 'Алматы' }],
  ['Объяви учение: пожар в Караганде, радиус 5 км', { is: 'drill', kind: 'fire', km: 5, where: 'Караганда' }],
  ['Алматыда оқу дабылын баста', { is: 'drill', where: 'Алматы' }],
  ['start a drill: flood in Atyrau', { is: 'drill', kind: 'flood', where: 'Atyrau' }],
  ['Заверши учения', { is: 'drill-end' }],
  ['end the drill', { is: 'drill-end' }],
  ['Погода по всем филиалам', { is: 'weather-all', day: 0 }],
  ['ауа райы барлық бөлімшелерде ертең', { is: 'weather-all', day: 1 }],
  ['weather at all my branches tomorrow', { is: 'weather-all', day: 1 }],
];
const others = [
  'пожары в Австралии', 'Есть ли сейчас ураганы?', 'наводнения в Бангладеш', 'Вьетнамды су басып қалыпты дейді, рас па?', 'можно ли в Красноярске открывать окна или опять надымили', 'дымно ли сейчас в Красноярске',
  'ближайшая аптека', 'где ближайшая больница', 'сколько школ в радиусе 5 км от Алматы', 'сколько людей живёт в Алматы', 'что произошло в 1988 году в Армении', 'землетрясения за неделю рядом с Алматы',
  'последи за пожарами возле Алматы', 'сообщи, если рядом будет пожар', 'где из филиалов будет дождь завтра', 'какие филиалы рядом с пожарами', 'мои места под угрозой', 'построй маршрут из Алматы в Астану без платных дорог', 'объезд 10 адресов завтра',
  'погода в Астане, Алматы и Шымкенте', 'Почему бывают наводнения', 'присылай мне сводку в 8 утра', 'Начни экскурсию по Алматы', 'расскажи о вулканах', 'Проверь мой журнал продаж',
];
describe('requests about dangers', () => {
  it.each(said)('%s', (text, ask) => expect(readRiskText(text)).toMatchObject(ask));
  it.each(others)('leaves to others: %s', (text) => expect(readRiskText(text)).toBeNull());
});

const HOUR = 3_600_000;
describe('smoke', () => {
  it('goes where the wind blows to, as far as its speed says', () => {
    const list = [{ at: 0, speed: 5, from: 270 }, { at: 24 * HOUR, speed: 5, from: 270 }];
    const way = drift([70, 0], 0, 6, (at) => windAt(list, at));
    expect(way).toHaveLength(6);
    expect(way.at(-1)!.km).toBeCloseTo(108, 0);
    expect(way.at(-1)!.to).toBeCloseTo(90, 0);
    const area = plume([70, 0], way);
    expect(area[0]).toEqual(area.at(-1));
    expect(Math.max(...area.map((p) => p[1]))).toBeCloseTo((Math.tan((20 * Math.PI) / 180) * 108) / 111.2, 1);
    expect(drift([70, 0], 23 * HOUR, 6, (at) => windAt(list, at))).toHaveLength(1);
  });
  it('turns over the north and not over the south', () => {
    const w = windAt([{ at: 0, speed: 4, from: 350 }, { at: 10, speed: 4, from: 10 }], 5)!;
    expect(Math.min(w.from, 360 - w.from)).toBeLessThan(1);
    expect(windAt([{ at: 0, speed: 4, from: 350 }], 5)).toBeNull();
  });
});
describe('water', () => {
  // A river on the left, a dam of 5 m, a hollow behind it, and low ground above it.
  const heights = [1, 2, 9, 1, /**/ 1, 2, 5, 1, /**/ 1, 1, 9, null];
  const water = heights.map((_, i) => i % 4 === 0);
  const ground = { w: 4, h: 3, heights, water };
  it('comes only where it can flow to', () => {
    const { depth, cells } = flood(ground, 2);
    expect(cells).toBe(3);
    expect(depth).toEqual([null, 1, null, null, null, 1, null, null, null, 2, null, null]);
  });
  it('goes over the dam when it is high enough', () => {
    const { depth } = flood(ground, 4);
    expect(depth[6]).toBe(0);
    expect(depth[3]).toBe(4);
    expect(depth[11]).toBeNull();
    expect(strips(ground, (i) => depth[i] !== null)).toEqual([{ y: 0, from: 1, to: 2 }, { y: 0, from: 3, to: 4 }, { y: 1, from: 1, to: 4 }, { y: 2, from: 1, to: 2 }]);
  });
  it('is not a pond in a garden', () => {
    const water = Array.from({ length: 25 }, (_, i) => i === 12 || i === 0 || i === 6);
    expect(largeWater({ w: 5, h: 5, water: water.map((v, i) => v && i === 12) }).some(Boolean)).toBe(false);
    expect(largeWater({ w: 5, h: 5, water }).filter(Boolean)).toHaveLength(3);
  });
  it('is not lifted by a bridge over the river', () => {
    const g = { w: 3, h: 1, heights: [1, 8, 6], water: [true, true, false] };
    expect(flood(g, 2).cells).toBe(0);
  });
});
describe('leaving a zone', () => {
  const line: LngLat[] = [[70, 0], [71, 0]];
  it('measures how much of the road lies in it', async () => {
    const { reach, through } = await import('./risk-run');
    const met = through(line, [70.5, 0], 11.1);
    expect(met.inside / 1000).toBeCloseTo(22.2, 0);
    expect(met.nearest).toBeLessThan(0.3);
    expect(through(line, [70.5, 1], 50).inside).toBe(0);
    expect([reach('earthquake', 4.5), reach('earthquake', 5.5), reach('earthquake', 7.8), reach('fire', null)]).toEqual([20, 50, 100, 10]);
  });
});
describe('the journal', () => {
  const event = { kind: 'earthquake', at: '2026-12-27T01:00:00Z', names: { ru: 'Алматы' }, position: [76.9, 43.2], value: 5.1 };
  const entry = { id: 'a', seq: 1, at: '2026-12-27T02:00:00Z', by: 'duty', action: 'acknowledged', text: '', drill: false, alert_id: 'x', drill_id: null, drill_name: null, event };
  it('reads what the server says and marks drills in every language', () => {
    const [one, two, three] = readEntries({ entries: [entry, { ...entry, action: 'drill_started', drill: true, drill_name: 'Толчок', event: null }, { ...entry, action: 'note', text: 'Собрались', drill: true, drill_name: 'Толчок', event: null }, { ...entry, action: 'from the future' }] });
    expect(entryText(one!, 'ru')).toBe('Принято: землетрясение, магнитуда 5,1, Алматы');
    expect(entryText(two!, 'ru')).toBe('УЧЕНИЕ. Учение начато: Толчок');
    expect(entryText(three!, 'en')).toBe('DRILL. Собрались');
    for (const lang of ['ru', 'kk', 'en'] as const) expect(entryText(three!, lang).startsWith(riskDict[lang].drill.mark)).toBe(true);
  });
  it('leaves out drills it cannot place', () => {
    const d = { id: 'd', drill: true, name: 'x', kind: 'fire', severity: 'critical', position: [70, 50], radius_km: 5, note: '', started: '2026-12-27T02:00:00Z', by: 'duty', ended: null };
    expect(readDrills([d, { ...d, position: 'here' }, { ...d, kind: 'party' }])).toHaveLength(1);
  });
});
