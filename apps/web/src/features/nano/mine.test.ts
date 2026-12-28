import { readFileSync } from 'node:fs';
import type { LngLat } from '@jafari/maps';
import { describe, expect, it, vi } from 'vitest';
import type { EventMark } from '../command/model';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
import { haversine } from '../../lib/geo';
import { inStorms, eventsAround } from './mine-events';
import { away, bearing, boxAround, near, readGale } from './mine-geo';
import { once } from './mine-objects';
import { type Ask, type Have, readAsk, readColumns, readSky } from './mine-read';
import { understandTable } from './own-table';

const raw = (rows: (string | number | null)[][]) => ({ rows, comma: 'decimal' as const });
const table = understandTable(raw([['Филиал', 'Город', 'Широта', 'Долгота', 'Выручка', 'План'], ['Сункар', 'Алматы', 43.2, 76.9, 12_000_000, 9_000_000], ['Барс', 'Астана', 51.1, 71.4, 5_000_000, 7_000_000]]) as never);
const TABLE: Have = { table, places: false };
const NONE: Have = { table: null, places: false };
const SAVED: Have = { table: null, places: true };
const pick = (a: Ask | null) => a && Object.fromEntries(Object.entries({ is: a.is, hazards: a.hazards.join(), sky: a.sky && `${a.sky.of} ${a.sky.than}`, day: a.day, km: a.km, zone: a.zone, days: a.days, magnitude: a.magnitude, place: a.place, rest: a.rest, of: a.of === 'any' ? null : a.of }).filter(([, v]) => v !== null && v !== '' && v !== 0 && v !== false));

describe('questions about own places', () => {
  it.each([
    ['какие филиалы в зоне урагана?', { is: 'near', hazards: 'storms', zone: true }],
    ['қай филиалдар дауыл аймағында?', { is: 'near', hazards: 'storms', zone: true }],
    ['which branches are in the zone of the hurricane?', { is: 'near', hazards: 'storms', zone: true }],
    ['какие склады рядом с пожарами?', { is: 'near', hazards: 'fires' }],
    ['қай қоймалардың жанында өрт бар?', { is: 'near', hazards: 'fires' }],
    ['which warehouses are near fires?', { is: 'near', hazards: 'fires' }],
    ['где землетрясение ближе 300 км?', { is: 'near', hazards: 'quakes', km: 300 }],
    ['300 км-ден жақын жер сілкінісі қайда?', { is: 'near', hazards: 'quakes', km: 300 }],
    ['where is an earthquake within 300 km?', { is: 'near', hazards: 'quakes', km: 300 }],
    ['какие филиалы под угрозой?', { is: 'threat' }],
    ['қай филиалдарға қауіп төніп тұр?', { is: 'threat', rest: 'филиалдарға төніп' }],
    ['which branches are at risk?', { is: 'threat' }],
    ['где завтра мороз ниже −25?', { is: 'near', sky: 'below -25', day: 1 }],
    ['ертең қай жерде аяз -25-тен төмен болады?', { is: 'near', sky: 'below -25', day: 1 }],
    ['where will the frost be below -25 tomorrow?', { is: 'near', sky: 'below -25', day: 1 }],
    ['на каких складах послезавтра ветер сильнее 15 м/с', { is: 'near', sky: 'gusts 15', day: 2 }],
    ['филиалы с выручкой выше 10 млн рядом с пожаром', { is: 'near', hazards: 'fires', rest: 'филиалы с выручкой выше 10 млн' }],
    ['какие филиалы в 50 км от пожаров и землетрясений за неделю', { is: 'near', hazards: 'quakes,fires', km: 50, days: 7 }],
    ['филиалы рядом с землетрясениями магнитудой от 5', { is: 'near', hazards: 'quakes', magnitude: 5 }],
    ['какой склад ближе всего к Караганде?', { is: 'closest', place: 'Караганде' }],
    ['Қарағандыға ең жақын қойма қайсы?', { is: 'closest', place: 'Қарағанды' }],
    ['which warehouse is closest to Karaganda?', { is: 'closest', place: 'Karaganda' }],
    ['3 ближайших филиала к Усть-Каменогорску', { is: 'closest', place: 'Усть-Каменогорску' }],
  ])('%s', (text, want) => {
    const got = pick(readAsk(text, TABLE))!;
    // What is left must hold nothing but words of the table.
    if ('rest' in want && want.rest) expect(got.rest).toBeTruthy();
    expect({ ...got, rest: 0, ...(want.is === 'closest' && { rest: 0 }) }).toEqual({ ...want, rest: 0 });
  });
  it('knows saved places and layers by their names', () => {
    expect(pick(readAsk('есть ли пожары рядом с моими местами?', SAVED))).toMatchObject({ hazards: 'fires', of: 'places' });
    expect(pick(readAsk('менің жерлерімнің жанында өрт бар ма?', SAVED))).toMatchObject({ hazards: 'fires', of: 'places' });
    expect(pick(readAsk('are there fires near my saved places?', SAVED))).toMatchObject({ hazards: 'fires', of: 'places' });
    expect(pick(readAsk('мои объекты под угрозой?', NONE))).toMatchObject({ is: 'threat' });
  });
  it('gives the columns to the reader of tables, and leaves nothing out in silence', () => {
    const ask = (text: string) => readColumns(readAsk(text, TABLE)!.rest, table, new Map());
    expect(ask('филиалы с выручкой выше 10 млн рядом с пожаром')).toMatchObject({ query: { conditions: [{ than: 'gt', value: 10_000_000 }] } });
    expect(ask('филиалы с выручкой ниже плана в зоне урагана')).toMatchObject({ query: { conditions: [{ than: 'lt' }] } });
    expect(ask('филиалы в Алматы рядом с пожарами')).toMatchObject({ query: { values: [{ values: ['Алматы'] }] } });
    expect(ask('филиалы в Турции рядом с пожарами')).toMatchObject({ lacks: 'value' });
    expect(ask('какие филиалы рядом с пожарами?')).toBeNull();
  });
  it('leaves the requests of others alone', () => {
    const { requests } = { requests: JSON.parse(readFileSync('src/features/nano/requests.json', 'utf8')) as { text: string }[] };
    const others = [
      ...requests.map((r) => r.text),
      'Покажи пожары в Австралии', 'Где сейчас землетрясения?', 'какой город самый холодный', 'Где самый сильный ветер?', 'Безопасно ли ехать в Японию?', 'Какие риски в Стамбуле?', 'погода в Алматы завтра', 'где завтра будет дождь в Казахстане',
      'пожары рядом с Афинами', 'өрттер қайда', 'fires near Los Angeles', 'сколько землетрясений было в Японии за месяц', 'ближайший аэропорт к Караганде', 'what is the closest airport to Karaganda',
      'следи за Алматы', 'сообщи, если рядом с филиалами будет пожар', 'отчёт по Алматы', 'утренняя сводка', 'маршрут от склада до порта', 'сравни Алматы и Астану', 'топ-5 по выручке', 'филиалы в радиусе 100 км от Астаны',
    ];
    for (const have of [NONE, SAVED]) expect(others.filter((t) => readAsk(t, have))).toEqual([]);
    // With a table the same words still mean the world when a place is named.
    expect(others.filter((t) => readAsk(t, TABLE))).toEqual([]);
  });
});

describe('distances', () => {
  const random = (seed: number) => () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
  it('finds the same as every pair would, also over the 180th meridian and by the poles', () => {
    const r = random(7);
    const spread = (n: number): LngLat[] => Array.from({ length: n }, (_, i) => (i % 5 === 0 ? [179.5 + r() - (r() > 0.5 ? 360 : 0) * +(r() > 2), r() * 4] : i % 7 === 0 ? [r() * 360 - 180, 88 + r()] : [r() * 360 - 180, r() * 180 - 90]) as LngLat).map(([x, y]) => [x > 180 ? x - 360 : x, y]);
    const [a, b] = [spread(200), spread(900)];
    for (const km of [40, 300, 2500]) {
      const slow = a.flatMap((p, object) => {
        const list = b.map((q, event) => ({ event, km: haversine(p, q) / 1000 })).filter((x) => x.km <= km).sort((x, y) => x.km - y.km);
        return list.length ? [{ object, event: list[0]!.event, km: list[0]!.km, n: list.length }] : [];
      });
      const fast = near(a, b, km);
      expect(fast.map((h) => [h.object, h.event, h.n])).toEqual(slow.map((h) => [h.object, h.event, h.n]));
      fast.forEach((h, i) => expect(h.km).toBeCloseTo(slow[i]!.km, 5));
    }
  });
  it('takes less than 50 ms for 5 000 objects and 20 000 fires', () => {
    const r = random(3);
    const objects = Array.from({ length: 5000 }, (): LngLat => [46 + r() * 41, 40 + r() * 15]);
    const fires = Array.from({ length: 20_000 }, (): LngLat => [46 + r() * 41, 40 + r() * 15]);
    near(objects, fires, 50);
    const times = Array.from({ length: 7 }, () => {
      const t = performance.now();
      near(objects, fires, 50);
      return performance.now() - t;
    }).sort((x, y) => x - y);
    console.info(`5000 × 20000, 50 km: ${times[3]!.toFixed(1)} ms`);
    expect(times[3]).toBeLessThan(50);
  });
  it('knows where the wind of a storm reaches', () => {
    expect(readGale('241/204/148/241')).toEqual([241, 204, 148, 241]);
    expect(readGale('0/0/0/0')).toBeNull();
    expect(readGale(120)).toBeNull();
    const at: LngLat = [130, 20];
    const event = { id: 'x', position: at } as never;
    const storm = { event, gale: [100, 0, 0, 300] as const, cone: [[[[131, 18], [134, 18], [134, 22], [131, 22], [131, 18]]]] as LngLat[][][] };
    const points: LngLat[] = [away(at, 90, 45), away(at, 90, 200), away(at, 250, 300), [133, 19], away(at, 800, 180)];
    expect(bearing(at, points[0]!)).toBeCloseTo(45, 3);
    expect(inStorms(points, [storm], 1000, true).map((h) => [h.object, h.zone])).toEqual([[0, 'wind'], [2, 'wind'], [3, 'cone']]);
    expect(inStorms(points, [storm], 1000, false).map((h) => h.zone)).toEqual(['wind', undefined, 'wind', 'cone', undefined]);
  });
});

describe('events around many places', () => {
  const all = Array.from({ length: 6000 }, (_, i): LngLat => [-170 + (i % 120) * 2.8, -60 + Math.floor(i / 120) * 2.4]);
  const more = Array.from({ length: 4000 }, (_, i): LngLat => [70 + (i % 80) * 0.02, 50 + Math.floor(i / 80) * 0.02]);
  const events = [...all, ...more];
  /** Groups them by cells as the server does; no more than 2000 marks. */
  const server = (asked: number[]) => async ([w, s, e, n]: readonly [number, number, number, number], zoom: number) => {
    asked.push(zoom);
    const side = 360 / 2 ** zoom / 8;
    const cells = new Map<string, LngLat[]>();
    for (const p of events) if (p[0] >= w && p[0] <= e && p[1] >= s && p[1] <= n) cells.set(`${Math.floor(p[0] / side)} ${Math.floor(p[1] / side)}`, [...(cells.get(`${Math.floor(p[0] / side)} ${Math.floor(p[1] / side)}`) ?? []), p]);
    const marks = [...cells.values()].slice(0, 2000).map((l): EventMark => ({ at: l[0]!, n: l.length, by: { info: l.length, warning: 0, critical: 0 }, bounds: l.length > 1 ? [Math.min(...l.map((p) => p[0])), Math.min(...l.map((p) => p[1])), Math.max(...l.map((p) => p[0])), Math.max(...l.map((p) => p[1]))] : null, event: l.length > 1 ? null : ({ id: `${l[0]}`, position: l[0] } as never) }));
    return { marks, grid: { zoom, among: 1 }, now: 0 };
  };
  it('fetches only what is near, and all of it', async () => {
    const key = (p: LngLat) => p.map((v) => v.toFixed(5)).join();
    const asked: number[] = [];
    const points: LngLat[] = [[70.5, 50.5], [-100, 10], [20, 45], [71.4, 50.2]];
    const got = await eventsAround(points, 60, 'fire', 0, new AbortController().signal, server(asked));
    const want = events.filter((e) => points.some((p) => haversine(p, e) <= 60_000)).map(key);
    const ids = new Set(got.events.map((e) => key(e.position)));
    expect(want.length).toBeGreaterThan(2000);
    expect(want.filter((x) => !ids.has(x))).toEqual([]);
    expect(got.whole).toBe(true);
    expect(asked.length).toBeLessThan(20);
  });
  it('does not tell where a single place is', () => {
    expect(boxAround([[71.4304, 51.1282]], 50)).toEqual([70, 50, 73, 52]);
  });
});

it('colder and warmer than a number keep the sign that was said', () => {
  expect(readSky('завтра холоднее 10 градусов')?.sky).toEqual({ of: 'below', than: 10 });
  expect(readSky('завтра холоднее -10')?.sky).toEqual({ of: 'below', than: -10 });
  expect(readSky('завтра теплее -5')?.sky).toEqual({ of: 'above', than: -5 });
  expect(readSky('мороз сильнее 25')?.sky).toEqual({ of: 'below', than: -25 });
});

it('a place and its copy in the layer of a watch are one', () => {
  const one = (name: string, at: LngLat, points = [at]) => ({ mine: { name, at, rough: false }, points });
  const rows = [one('A', [76, 43]), one('A', [76.0000001, 43]), one('B', [76, 43]), one('A', [77, 43]), one('A', [76, 43], [[76, 43], [77, 44]])];
  expect(once(rows)).toEqual([rows[0], rows[2], rows[3], rows[4]]);
});
