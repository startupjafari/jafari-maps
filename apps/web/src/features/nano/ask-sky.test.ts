import { describe, expect, it, vi } from 'vitest';
import type { LngLat } from '@jafari/maps';
import type { Hour } from './judge';
import * as J from './sky-judge';
import { readSkyText } from './sky-read';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const said: [string, object][] = [
  ['Когда закончится дождь в Алматы?', { is: 'until', where: 'Алматы' }],
  ['долго ещё будет идти снег', { is: 'until', where: null }],
  ['Астанада жаңбыр қашан тоқтайды', { is: 'until', where: 'Астана' }],
  ['When will the rain stop in London?', { is: 'until', where: 'London' }],
  ['Какой день лучше для поездки в Боровое?', { is: 'best', for: 'trip' }],
  ['лучший день для заливки бетона в Караганде', { is: 'best', for: 'work', where: 'Караганда' }],
  ['Шымкентте құрылысқа қай күн қолайлы?', { is: 'best', for: 'work', where: 'Шымкент' }],
  ['best day for a picnic in Almaty', { is: 'best', for: 'trip', where: 'Almaty' }],
  ['Когда можно работать краном в Астане?', { is: 'calm', tool: 'crane', limit: null, where: 'Астана' }],
  ['окно без ветра для дрона в Актау, порог 6 м/с', { is: 'calm', tool: 'drone', limit: 6, where: 'Актау' }],
  ['Дрон ұшыруға Алматыда қашан болады?', { is: 'calm', tool: 'drone', where: 'Алматы' }],
  ['When is there a calm window for a crane in Atyrau, limit 12 m/s', { is: 'calm', tool: 'crane', limit: 12, where: 'Atyrau' }],
  ['Когда закат в Алматы', { is: 'sun', what: 'set', where: 'Алматы', day: 0 }],
  ['во сколько завтра рассвет в Астане?', { is: 'sun', what: 'rise', where: 'Астана', day: 1 }],
  ['Алматыда күн қашан батады?', { is: 'sun', what: 'set', where: 'Алматы' }],
  ['what time is sunset in Paris', { is: 'sun', what: 'set', where: 'Paris' }],
  ['Куда падает тень от здания 30 м в Алматы в 15:00', { is: 'shadow', height: 30, hour: 15, where: 'Алматы' }],
  ['тень от дома 9 этажей в Астане', { is: 'shadow', height: 27, hour: null, where: 'Астана' }],
  ['shadow of a 50 m building in London', { is: 'shadow', height: 50, where: 'London' }],
  ['Будет ли гололёд на дороге из Алматы в Талдыкорган?', { is: 'ice', where: 'Алматы', to: 'Талдыкорган' }],
  ['риск гололёда в Караганде', { is: 'ice', where: 'Караганда', to: null }],
  ['Астанада көктайғақ бола ма', { is: 'ice', where: 'Астана' }],
  ['is the road icy from Almaty to Bishkek', { is: 'ice', where: 'Almaty', to: 'Bishkek' }],
  ['Можно ли сегодня бегать в Алматы, какой воздух?', { is: 'air', where: 'Алматы' }],
  ['нужна ли маска, какой воздух в Караганде', { is: 'air', where: 'Караганда' }],
  ['Когда пролетит МКС над Алматы', { is: 'pass', where: 'Алматы' }],
  ['ХҒС Астанадан қашан көрінеді', { is: 'pass', where: 'Астана' }],
  ['when can I see the ISS in Berlin', { is: 'pass', where: 'Berlin' }],
];
/** Said to others: the show, the weather of a place, a file of the user. */
const others = [
  'где мкс', 'where is the ISS now', 'МКС где пролетает', 'Покажи закат в Алматы', 'покажи Алматы на рассвете', 'идёт ли дождь в Лондоне', 'какой воздух в Пекине', 'можно ли в Красноярске открывать окна или опять надымили',
  'ветер в Астане', 'во сколько лучше выйти на пробежку в Алматы', 'Пригодится ли дождевик в Бергене?', 'Куда лучше поехать отдыхать', 'построй маршрут из Алматы в Астану', 'где открыть аптеку в Алматы',
  'почему идёт дождь', 'лучший район для магазина стройматериалов', 'where to build a warehouse', 'Какие филиалы попадут под дождь', 'объезд 10 адресов завтра', 'Почему небо голубое',
];

describe('requests about the sky', () => {
  it.each(said)('%s', (text, ask) => expect(readSkyText(text)).toMatchObject(ask));
  it.each(others)('leaves to others: %s', (text) => expect(readSkyText(text)).toBeNull());
});

const T0 = Date.UTC(2026, 11, 27);
const H = J.HOUR;
const h = (i: number, rain: number | null, more: Partial<J.Sky> = {}): J.Sky => ({ at: T0 + i * 6 * H, temperature: 5, wind: 2, gusts: 4, rain, clouds: 50, dew: 0, lies: 0, ...more });

describe('what the hours say', () => {
  it('finds the end of the rain, its beginning, or says that there is none', () => {
    const now = T0 + H;
    expect(J.until([h(0, 0), h(1, 1), h(2, 0.4), h(3, 0), h(4, 0)], now)).toEqual({ is: 'ends', ends: { from: T0 + 6 * H, to: T0 + 12 * H }, dry: T0 + 24 * H });
    expect(J.until([h(0, 0), h(1, 0), h(2, 2), h(3, 0)], now)).toEqual({ is: 'later', begins: { from: T0 + 6 * H, to: T0 + 12 * H }, ends: { from: T0 + 6 * H, to: T0 + 12 * H } });
    expect(J.until([h(0, 0), h(1, 0), h(2, 0.05)], now)).toEqual({ is: 'dry', to: T0 + 12 * H });
    expect(J.until([h(0, 0), h(1, 3), h(2, 1)], now)).toEqual({ is: 'goes', to: T0 + 12 * H });
    expect(J.until([h(0, 0), h(1, null)], now)).toBeNull();
  });
  it('takes the dry and calm day for a trip', () => {
    const list = J.days([h(0, 0), h(1, 6), h(2, 6), h(3, 0), h(4, 0), h(5, 0), h(6, 0)], 0, T0, 'trip');
    expect(list.map((d) => [d.day - Math.floor(T0 / (24 * H)), d.bad])).toEqual([[1, []], [0, ['rain']]]);
  });
  it('keeps to the limit at every hour of a window', () => {
    const hours = [3, 5, 12, 4, 4, 4].map((gusts, i): Hour => h(i, 0, { gusts }));
    const list = J.calms(hours, 10, T0, Infinity);
    expect(list.map((c) => [(c.from - T0) / H, (c.to - T0) / H])).toEqual([[0, 6], [18, 30]]);
    expect(J.calms(hours, 4, T0, Infinity)).toEqual([]);
  });
  it('knows sunset and sunrise to the minute', () => {
    const almaty: LngLat = [76.95, 43.25];
    // By the equations of NOAA: 07:23 and 16:23 at UTC+5.
    const s = J.sunDay(almaty, Date.UTC(2026, 11, 27, 6), 0);
    expect(Math.abs(s.rise! - Date.UTC(2026, 11, 27, 2, 23))).toBeLessThan(3 * 60_000);
    expect(Math.abs(s.set! - Date.UTC(2026, 11, 27, 11, 23))).toBeLessThan(3 * 60_000);
    expect(J.sunDay([20, 78], Date.UTC(2026, 11, 27, 12), 0)).toMatchObject({ rise: null, set: null, up: false });
    expect(J.sunDay([20, 78], Date.UTC(2026, 5, 21, 12), 0)).toMatchObject({ rise: null, set: null, up: true });
  });
  it('casts the shadow away from the Sun', () => {
    const noon = Date.UTC(2026, 2, 20, 12, 7);
    const s = J.shadow(10, noon, [0, 45])!;
    expect(s.length).toBeCloseTo(10, 0);
    expect(Math.min(s.to, 360 - s.to)).toBeLessThan(4);
    expect(J.shadow(10, noon + 4 * H, [0, 45])!.to).toBeGreaterThan(45);
    expect(J.shadow(10, noon + 12 * H, [0, 45])).toBeNull();
  });
  it('tells a frozen rain from dry frost and from warm weather', () => {
    const last = (...list: J.Sky[]) => J.ice(list).at(-1)!;
    expect(last(h(0, 2, { temperature: 3 }), h(1, 0, { temperature: -2 }))).toMatchObject({ is: 'high', why: 'freezes' });
    expect(last(h(0, 0, { temperature: -8 }), h(1, 1, { temperature: -8 }))).toMatchObject({ is: 'some', why: 'snow' });
    expect(last(h(0, 0, { temperature: -8 }), h(1, 0, { temperature: -8, dew: -14 }))).toMatchObject({ is: 'low', why: null });
    expect(last(h(0, 3, { temperature: 12 }), h(1, 3, { temperature: 11 }))).toMatchObject({ is: 'none' });
  });
  it('advises by the steps of PM2.5', () => {
    expect([5, 9, 20, 50, 100, 300].map(J.breath)).toEqual([0, 0, 1, 2, 3, 4]);
    expect(J.middle([3, 100, 5])).toBe(5);
    expect(J.middle([4, 6])).toBe(5);
  });
});
