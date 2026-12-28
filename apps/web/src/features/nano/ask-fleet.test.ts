import { describe, expect, it, vi } from 'vitest';
import type { LngLat } from '@jafari/maps';
import type { Fix } from '../command/tracks';
import { readDayText } from './day-words';
import { planFleet, run, type Fleet } from './day-fleet';
import { namedIn } from './fleet-run';
import { wantsOf } from './fleet-round';
import { fromLine, sumOf, visitsOf } from './fleet-sum';
import { readCars, readFleetText, readWindow } from './fleet-words';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

describe('requests about own vehicles', () => {
  it.each<[string, object]>([
    ['где сейчас мои машины', { kind: 'where' }], ['Где наши грузовики?', { kind: 'where' }], ['покажи мои машины на карте', { kind: 'where' }], ['где машина Газель-7', { kind: 'where' }], ['Менің көліктерім қайда?', { kind: 'where' }], ['where are my cars', { kind: 'where' }], ['show our fleet', { kind: 'where' }],
    ['какая машина ближе к клиенту на Абая 10', { kind: 'near', to: 'Абая 10' }], ['Какая машина ближе всего к Талгару', { kind: 'near', to: 'Талгару' }], ['Абай 10-ға қай көлік жақын', { kind: 'near', to: 'Абай 10' }], ['which car is closest to Talgar', { kind: 'near', to: 'Talgar' }], ['какая машина ближе к клиенту', { kind: 'near', to: null }],
    ['где была машина Газель-7 вчера', { kind: 'track', span: 'yesterday' }], ['покажи путь фургона за вчера', { kind: 'track', span: 'yesterday' }], ['Кеше көлік қайда болды', { kind: 'track', span: 'yesterday' }], ['where was the van yesterday', { kind: 'track', span: 'yesterday' }],
    ['отчёт по машинам за неделю', { kind: 'report', span: 'week' }], ['пробег машин за вчера', { kind: 'report', span: 'yesterday' }], ['сколько проехала машина 7 сегодня', { kind: 'report', span: 'today' }], ['mileage report for my vans last week', { kind: 'report', span: 'week' }], ['Көліктердің апталық есебі', { kind: 'report' }],
    ['когда машина въезжала в Талгар вчера', { kind: 'visits', place: 'Талгар', span: 'yesterday' }], ['Во сколько грузовик выехал из зоны Конаев', { kind: 'visits', place: 'Конаев', span: 'today' }], ['сообщи, когда машина въедет в Талгар', { kind: 'watch', place: 'Талгар' }], ['tell me when the van enters Talgar', { kind: 'watch', place: 'Talgar' }], ['сообщи, когда машина въедет в Талгар в радиусе 2 км', { kind: 'watch', place: 'Талгар', metres: 2000 }],
    ['отклонялась ли машина от маршрута вчера', { kind: 'off', live: false, span: 'yesterday' }], ['следи, чтобы машина не отклонилась от маршрута', { kind: 'off', live: true }],
    ['сделай ссылку для клиента: машина едет в Талгар', { kind: 'link', to: 'Талгар', hours: null }], ['ссылка о прибытии груза в Конаев на 6 часов', { kind: 'link', to: 'Конаев', hours: 6 }], ['arrival link for the customer to Talgar', { kind: 'link' }], ['покажи ссылки для клиентов', { kind: 'links' }],
  ])('%s', (text, want) => expect(readFleetText(text, false)).toMatchObject(want));

  it('going by car is not asking where the cars are', () => {
    expect(readFleetText('Алматыдан 30 минутта көлікпен қайда жетемін', false)).toBeNull();
    expect(readFleetText('vehicle report for the week', false)).toMatchObject({ kind: 'report', span: 'week' });
  });
  it('a delay is of the round that is shown', () => {
    expect(readFleetText('опаздываем на 40 минут', true)).toEqual({ kind: 'late', minutes: 40 });
    expect(readFleetText('задержка полчаса, пересчитай день', true)).toEqual({ kind: 'late', minutes: 30 });
    expect(readFleetText('we are an hour late', true)).toEqual({ kind: 'late', minutes: 60 });
    expect(readFleetText('опаздываем на 40 минут', false)).toBeNull();
  });
  it('the hour of leaving is no part of the name', () => {
    expect(readDayText('Объедь Талгар, Каскелен и Конаев, выезд из Алматы в 9, вернуться', false)).toMatchObject({ start: 'Алматы', leave: 540, back: true });
    expect(readDayText('Visit Talgar, Kaskelen and Konaev in one day, starting from Almaty at 8:30', false)).toMatchObject({ start: 'Almaty', leave: 510 });
  });
  it('a vehicle is named by its whole name', () => {
    const all = [{ id: 'g7', name: 'Газель 7 (вымышленная)' }, { id: 'g77', name: 'Газель 77' }, { id: 'van', name: '' }];
    const named = (s: string) => namedIn(s, all).map((d) => d.id);
    expect(named('где была машина Газель-7 вчера')).toEqual(['g7']);
    expect(named('где Газель 77')).toEqual(['g77']);
    expect(named('where is van')).toEqual(['van']);
    expect(named('где мои машины')).toEqual([]);
  });
  it('hours and loads stay with a place the map calls otherwise', () => {
    const cars = readCars('Объедь двумя машинами Талгар (10–12, 5 мест), Каскелен (до 15, 4 места) и Конаев')!;
    const at: LngLat = [77, 43];
    const got = wantsOf([{ name: 'Талғар', at, said: 'Талгар' }, { name: 'Қаскелең', at, said: 'Каскелен' }, { name: 'Қонаев', at, said: 'Конаев' }], cars);
    expect(got.map((x) => [x.window, x.load])).toEqual([[{ from: 600, to: 720 }, 5], [{ from: 0, to: 900 }, 4], [null, 1]]);
  });
  it('several cars', () => {
    expect(readCars('Объедь эти точки двумя машинами, вместимость 10')).toMatchObject({ vehicles: 2, capacity: 10, rest: 'Объедь эти точки' });
    expect(readCars('Объедь филиалы на 3 машинах завтра, по 8 заказов на машину')).toMatchObject({ vehicles: 3, capacity: 8 });
    expect(readCars('Visit these points with 2 vans')).toMatchObject({ vehicles: 2, capacity: null });
    expect(readCars('Объедь эти точки на машине')).toBeNull();
    expect(readCars('Объедь Талгар (10–12, 5 мест), Каскелен (до 14) и Конаев')).toMatchObject({ vehicles: 1, rest: 'Объедь Талгар , Каскелен и Конаев', marks: [{ before: 'Объедь Талгар', window: { from: 600, to: 720 }, load: 5 }, { window: { from: 0, to: 840 }, load: null }] });
    expect(readWindow('10–12, 5 мест')).toEqual({ from: 600, to: 720 });
    expect(readWindow('с 9:30 до 11')).toEqual({ from: 570, to: 660 });
  });
  it('leaves other requests to the others', () => {
    for (const text of [
      'где Иван', 'где мой муж', 'где сейчас мой телефон', 'где взять машину напрокат', 'на машине из Тбилиси в Батуми', 'где купить автомобиль', 'маршрут на грузовике из Алматы в Астану', 'сколько ехать на машине', 'где заправить машину', 'Жапонияны аралат', 'проследи за человеком',
      'где пробки', 'отчёт о Камчатке', 'хочу поехать на машине из Берлина в Прагу', 'by car to Rome', 'парковка для грузовиков рядом', 'где ремонт машин', 'автомойка рядом', 'куда доеду за 30 минут на машине', 'поделись ссылкой', 'сообщи, когда будет землетрясение в Алматы', 'where to rent a car in Rome',
      'предупреди о снеге в Астане', 'Объедь Алматы, Талгар и Каскелен', 'какой транспорт ходит в Талгар',
    ]) expect([text, readFleetText(text, false)]).toEqual([text, null]);
  });
});

const fix = (min: number, x: number, speed: number | null = null): Fix => ({ at: min * 60_000, position: [76 + x / 81_000, 43.25], speed, heading: null });
describe('what a track tells', () => {
  it('way, stops and silence', () => {
    // 10 minutes on the way, 20 standing with a wandering receiver, silence with a jump, and on.
    const a = [...Array.from({ length: 11 }, (_, i) => fix(i, i * 500, 10)), ...Array.from({ length: 20 }, (_, i) => fix(11 + i, 5000 + (i % 2) * 15, 0))];
    const b = [fix(60, 9000), fix(61, 9500), fix(62, 10_000)];
    const s = sumOf([a, b])!;
    expect(s.metres / 6000).toBeCloseTo(1, 1);
    expect(s.stands).toHaveLength(1);
    expect(s.standing / 60_000).toBe(20);
    expect(s.silent / 60_000).toBe(30);
    expect(s.moving / 60_000).toBe(12);
    expect(s.fastest).toBe(10);
    expect(sumOf([])).toBeNull();
  });
  it('comes and goes', () => {
    const near = (m: number, slack: number) => Math.abs(m) <= 1000 + slack;
    const inside = (p: LngLat, slack: number) => near((p[0] - 76) * 81_000, slack);
    const track = [fix(0, 3000), fix(1, 900), fix(2, 1020), fix(3, 980), fix(4, 2000), fix(5, 0)];
    expect(visitsOf(track, inside)).toEqual([{ in: 60_000, out: 240_000 }, { in: 300_000, out: null }]);
    expect(visitsOf([fix(0, 0), fix(1, 5000)], inside)).toEqual([{ in: null, out: 60_000 }]);
    expect(fromLine([76.01, 43.251], [[76, 43.25], [76.02, 43.25]])).toBeCloseTo(111.3, 0);
  });
});

describe('a day of several vehicles', () => {
  // Places on a line, a minute apart by their numbers.
  const line = (xs: number[]) => [0, ...xs].map((a) => [0, ...xs].map((b) => Math.abs(a - b) * 60));
  const base = (xs: number[], more: Partial<Fleet> = {}): Fleet => ({ times: line(xs), stops: xs.map(() => ({ open: 0, close: 1e6, load: 1 })), vehicles: 2, capacity: null, stay: 60, most: 36_000, back: true, ...more });
  it('parts the places and does all of them', () => {
    const p = planFleet(base([-10, -12, 10, 12]));
    expect(p.left).toEqual([]);
    expect(p.tours.map((t) => t.order.toSorted()).toSorted()).toEqual([[1, 2], [3, 4]]);
  });
  it('keeps to hours and load', () => {
    const f = base([5, 6, 7, 8, 9], { capacity: 2 });
    const p = planFleet(f);
    expect(p.left).toHaveLength(1);
    for (const t of p.tours) expect(t.load).toBeLessThanOrEqual(2);
    const w = base([5, 10], { vehicles: 1, stops: [{ open: 1200, close: 1500, load: 1 }, { open: 0, close: 700, load: 1 }] });
    expect(planFleet(w).tours[0]!.order).toEqual([2, 1]);
    // It waits for the hour.
    expect(run(w, [1])!.begin).toEqual([1200]);
    expect(planFleet(base([5, 1000])).left).toEqual([2]);
  });
  it('never breaks a rule on many random days', () => {
    let seed = 3;
    const chance = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
    for (let k = 0; k < 30; k++) {
      const xs = Array.from({ length: 12 }, () => chance(60) - 30);
      const f = base(xs, { vehicles: 3, capacity: 9, stops: xs.map(() => { const open = chance(5000); return { open, close: open + 2000 + chance(9000), load: 1 + chance(3) }; }), most: 20_000 });
      const p = planFleet(f);
      expect([...p.tours.flatMap((t) => t.order), ...p.left].toSorted((a, b) => a - b)).toEqual(xs.map((_, i) => i + 1));
      for (const t of p.tours) expect(run(f, t.order)).toEqual(t);
    }
  });
});
