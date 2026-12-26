import { describe, expect, it } from 'vitest';
import { answersDict } from '../../i18n/nano-answers';
import { ahead, discomfort, type Event, type Hour, judge, type Known, outing, outlook, pack } from './judge';

const event = (x: Partial<Event>): Event => ({ at: [0, 0], value: null, level: 'info', km: 10, name: '', ...x });
const none = { n: 0, events: [] };
const mild = { min: 10, max: 18, gusts: 6, rain: 0, snow: 0, clouds: 80 };
const calm: Known = { quakes: none, fires: none, volcanoes: none, storms: none, air: none, weather: mild };
const rankOf = (k: Partial<Known>, of: string) => judge({ ...calm, ...k }).findings.find((f) => f.of === of)!.rank;
const some = (...events: Event[]) => ({ n: events.length, events });

describe('dangers', () => {
  it('are none where nothing is, and what is not known is said apart', () => {
    expect(judge(calm).findings.every((f) => f.rank === 'calm')).toBe(true);
    const { findings, unknown } = judge({ ...calm, storms: null, weather: null });
    expect(unknown).toEqual(['storms', 'weather']);
    expect(findings).toHaveLength(4);
  });
  it.each([
    ['quakes', { quakes: some(event({ value: 3.1 })) }, 'calm'],
    ['quakes', { quakes: some(event({ value: 3.1 }), event({ value: 4.6 })) }, 'watch'],
    ['quakes', { quakes: some(event({ value: 6.2 })) }, 'danger'],
    ['fires', { fires: some(event({ km: 40 })) }, 'watch'],
    ['fires', { fires: some(event({ km: 40, level: 'critical' })) }, 'watch'],
    ['fires', { fires: some(event({ km: 40 }), event({ km: 12, level: 'warning' })) }, 'danger'],
    ['volcanoes', { volcanoes: some(event({ km: 250 })) }, 'watch'],
    ['volcanoes', { volcanoes: some(event({ km: 60 })) }, 'danger'],
    ['storms', { storms: some(event({ km: 900 })) }, 'watch'],
    ['storms', { storms: some(event({ km: 300 })) }, 'danger'],
    ['air', { air: some(event({ value: 90 })) }, 'watch'],
    ['air', { air: some(event({ value: 200, level: 'warning' })) }, 'danger'],
    ['weather', { weather: { ...mild, min: -28 } }, 'watch'],
    ['weather', { weather: { ...mild, gusts: 27 } }, 'danger'],
    ['weather', { weather: { ...mild, rain: 55 } }, 'danger'],
  ] as const)('%s %#', (of, known, rank) => expect(rankOf(known as Partial<Known>, of)).toBe(rank));
  it('begin with the worst, and name what it is given for', () => {
    const { findings } = judge({ ...calm, storms: some(event({ km: 300, name: 'a' })), quakes: some(event({ value: 4.7 }), event({ value: 5.1, name: 'b' })) });
    expect(findings.slice(0, 2).map((f) => [f.of, f.worst!.name])).toEqual([['storms', 'a'], ['quakes', 'b']]);
  });
  it('are never called safe', () => {
    const { none: ru } = answersDict.ru.risk;
    expect([ru, answersDict.en.risk.none, answersDict.kk.risk.none].join(' ')).not.toMatch(/безопасн|\bsafe|қауіпсіз/i);
  });
});

const hour = (at: number, x: Partial<Hour> = {}): Hour => ({ at: at * 3_600_000, temperature: 15, wind: 3, gusts: 5, rain: 0, clouds: 50, ...x });
describe('advice', () => {
  it('follows the forecast', () => {
    expect(pack({ min: -30, max: -20, gusts: 5, rain: 3, snow: 3, clouds: 90 }, 300)).toEqual(['arctic', 'snowboots']);
    expect(pack({ min: 3, max: 9, gusts: 6, rain: 5, snow: 0, clouds: 90 }, 10)).toEqual(['coat', 'umbrella']);
    expect(pack({ min: 3, max: 9, gusts: 18, rain: 5, snow: 0, clouds: 90 }, 10)).toEqual(['coat', 'windproof']);
    expect(pack({ min: 26, max: 38, gusts: 6, rain: 0, snow: 0, clouds: 5 }, 10)).toEqual(['heat', 'sun']);
    expect(pack({ min: 2, max: 22, gusts: 6, rain: 0, snow: 0, clouds: 5 }, 3600)).toEqual(['coat', 'light', 'layers', 'sun', 'heights']);
  });
  it('sums up the hours', () => {
    expect(outlook([hour(0, { temperature: -3, rain: 2 }), hour(6, { temperature: 6, rain: 1, gusts: 11, clouds: 20 })])).toEqual({ min: -3, max: 6, gusts: 11, rain: 3, snow: 2, clouds: 20 });
    expect(outlook([hour(0, { temperature: null })])).toBeNull();
    expect(ahead([hour(0), hour(6), hour(12), hour(96)], 7 * 3_600_000, 72).map((h) => h.at / 3_600_000)).toEqual([6, 12]);
  });
  it('finds the best hour of the day by the sun, not of the night', () => {
    const day = [hour(0, { temperature: 20 }), hour(6, { temperature: 5 }), hour(12, { temperature: 17 }), hour(18, { temperature: 14, rain: 4 }), hour(30, { temperature: 21 })];
    const o = outing(day, 0, 5 * 3_600_000, 0)!;
    expect([o.best.at / 3_600_000, o.hours.length, o.same, o.bad]).toEqual([12, 3, false, false]);
    expect(outing(day, 0, 5 * 3_600_000, 1)!.best.temperature).toBe(21);
    expect(outing(day, 0, 5 * 3_600_000, 5)).toBeNull();
    // It is already evening there.
    expect(outing(day, 180, 5 * 3_600_000, 0)!.hours.map((h) => h.at / 3_600_000)).toEqual([6]);
    expect(outing([hour(12, { temperature: -34 })], 0, 0, 0)!.bad).toBe(true);
  });
  it('likes 20 degrees without wind and rain', () => expect(discomfort(hour(0, { temperature: 20 }))).toBeLessThan(discomfort(hour(0, { rain: 3 }))));
});
