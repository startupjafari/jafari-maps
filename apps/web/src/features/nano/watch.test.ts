import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
import { understandTable } from './own-table';
import type { Have } from './mine-read';
import { readWatching } from './watch-read';
import { readBrief } from './brief-data';
import { wantsBrief } from './brief-read';
import type { Happening } from '../command/model';
import { newOf } from './watch-run';

const raw = (rows: (string | number | null)[][]) => ({ rows, comma: 'decimal' as const });
const table = understandTable(raw([['Филиал', 'Широта', 'Долгота', 'Выручка'], ['А', 43.2, 76.9, 5], ['Б', 51.1, 71.4, 9]]) as never);
const own: Have = { table, places: false };
const none: Have = { table: null, places: false };
const start = (text: string, have = own) => {
  const r = readWatching(text, have);
  // Nothing of the request may be taken for a column.
  if (r?.do === 'start' && r.own) expect(r.own.rest, text).toBe('');
  return r?.do === 'start' ? { hazards: r.hazards, km: r.km, own: !!r.own, place: r.place, magnitude: r.magnitude } : r;
};

it('the brief of the morning', () => {
  for (const s of ['утренняя сводка', 'Покажи утреннюю сводку', 'сводка на сегодня', 'сводка по моим объектам', 'что сегодня по моим объектам?', 'что нового у моих филиалов?', 'присылай сводку каждое утро', 'таңғы шолу', 'таңғы шолуды көрсет', 'morning brief', 'show me the morning brief', "what's new at my branches today?", 'what happened near my places?']) expect(wantsBrief(s), s).toBe(true);
  for (const s of ['сводка погоды в Астане', 'что сегодня за погода', 'что нового в мире', 'утро в Алматы', 'morning in Rome', 'report about Almaty', 'отчёт об Алматы', "what is near my house's river", 'какие филиалы рядом с пожарами']) expect(wantsBrief(s), s).toBe(false);
});

it('a brief of the server is read whole, and what it does not have is not made up', () => {
  const event = { id: 'a/x', source: 'a', object: 'x', kind: 'fire', severity: 'warning', value: 60, names: {}, at: '2026-12-26T01:00:00Z', position: [76.1, 43], observed: null, status: 'current', also: [] };
  const b = readBrief({ day: '2026-12-26', created: '2026-12-26T02:00:00Z', objects: 2, skipped_layers: 0, weather: null, events: [{ kind: 'fire', radius_km: 50, days: 1, objects: 1, sources: [{ id: 'a', status: 'current', attribution: 'Net a', fetched: null }], hits: [{ name: 'Склад', position: [76, 43], events: 2, km: 4.1, event }] }] });
  expect(b).toMatchObject({ day: '2026-12-26', server: true, events: [{ old: false }], objects: 2, weather: null, sources: ['Net a'] });
  expect(b.events.map((e) => [e.of, e.hits[0]!.km, e.hits[0]!.event.id])).toEqual([['fires', 4.1, 'a/x']]);
});

it('a vehicle off its way is not a hazard near a place', () => {
  expect(readWatching('следи, чтобы машина Газель 7 не отклонилась от маршрута', { table: null, places: false })).toBeNull();
});

describe('what is new', () => {
  const e = (id: string, position: [number, number], value: number | null = null, also: { source: string; object: string }[] = []): Happening => ({ id: `s/${id}`, source: 's', object: id, kind: 'fire', level: 'info', value, names: {}, at: 0, position, observed: null, status: 'local', also });
  const at: [number, number][] = [[76, 43]];
  it('the first look is silent, one event is told once, under any of its names', () => {
    const first = newOf('quakes', [e('a', [76.1, 43], 5)], at, 300, null, null);
    expect(first.fresh).toEqual([]);
    const next = newOf('quakes', [e('a', [76.1, 43], 5), e('b', [76.1, 43], 5, [{ source: 's', object: 'a' }]), e('c', [76.5, 43], 4.6), e('weak', [76.1, 43], 3), e('far', [90, 43], 7)], at, 300, null, first.seen);
    expect(next.fresh.map((x) => x.event.id)).toEqual(['s/c']);
    expect(newOf('quakes', [e('c', [76.5, 43], 4.6)], at, 300, null, next.seen).fresh).toEqual([]);
    // It was weighed again and is strong enough now.
    expect(newOf('quakes', [e('weak', [76.1, 43], 4.7)], at, 300, null, next.seen).fresh).toHaveLength(1);
  });
  it('a fire seen again by another satellite is the same fire', () => {
    const { seen } = newOf('fires', [e('a', [76.1, 43])], at, 50, null, null);
    const next = newOf('fires', [e('b', [76.11, 43]), e('c', [76.4, 43])], at, 50, null, seen);
    expect(next.fresh.map((x) => x.event.id)).toEqual(['s/c']);
  });
});

describe('what is asked to be watched', () => {
  it('own places', () => {
    const both = { hazards: ['quakes', 'fires'], km: null, own: true, place: '', magnitude: null };
    expect(start('сообщи, если рядом с филиалами будет пожар или землетрясение')).toEqual(both);
    expect(start('филиалдардың жанында өрт немесе жер сілкінісі болса, хабарла')).toEqual(both);
    expect(start('tell me if there is a fire or an earthquake near my branches')).toEqual(both);
    expect(start('следи за моими филиалами')).toEqual({ hazards: [], km: null, own: true, place: '', magnitude: null });
    expect(start('предупреди о землетрясениях сильнее 5 ближе 200 км от филиалов')).toEqual({ hazards: ['quakes'], km: 200, own: true, place: '', magnitude: 5 });
    expect(start('let me know if there is an earthquake stronger than 5 within 200 km of Osaka')).toMatchObject({ hazards: ['quakes'], km: 200, magnitude: 5, place: 'Osaka' });
    expect(start('следи за пожарами')).toEqual({ hazards: ['fires'], km: null, own: true, place: '', magnitude: null });
  });
  it('a place', () => {
    const almaty = { hazards: [], km: null, own: false, magnitude: null };
    expect(start('следи за Алматы', none)).toEqual({ ...almaty, place: 'Алматы' });
    expect(start('Алматыны бақыла', none)).toEqual({ ...almaty, place: 'Алматыны' });
    expect(start('watch Almaty', none)).toEqual({ ...almaty, place: 'Almaty' });
    expect(start('следи за Усть-Каменогорском')).toEqual({ ...almaty, place: 'Усть-Каменогорском' });
    expect(start('сообщи, если рядом с Карагандой будет пожар', none)).toEqual({ hazards: ['fires'], km: null, own: false, place: 'Карагандой', magnitude: null });
    expect(start('следи за пожарами', none)).toEqual({ hazards: ['fires'], km: null, own: false, place: '', magnitude: null });
  });
  it('the list and the end', () => {
    for (const s of ['за чем ты следишь?', 'мои наблюдения', 'нені бақылап тұрсың?', 'what are you watching?']) expect(readWatching(s, none), s).toEqual({ do: 'list' });
    for (const s of ['перестань следить', 'хватит следить', 'бақылауды тоқтат', 'stop watching']) expect(readWatching(s, none), s).toEqual({ do: 'stop', name: '' });
    expect(readWatching('перестань следить за Алматы', none)).toEqual({ do: 'stop', name: 'Алматы' });
    expect(readWatching('stop watching Almaty', none)).toEqual({ do: 'stop', name: 'Almaty' });
  });
  it('requests of others', () => {
    for (const s of ['следи за МКС', 'следи за самолётом', 'watch the ISS', 'расскажи о пожарах', 'когда было землетрясение в Алматы', 'tell me when was the last earthquake', 'скажи погоду в Алматы', 'стоп', 'останови', 'watchtower', 'какие филиалы рядом с пожарами?', 'сообщи погоду', 'лети в Рим']) expect(readWatching(s, own), s).toBeNull();
    const all = JSON.parse(readFileSync('src/features/nano/requests.json', 'utf8')) as unknown;
    const texts: string[] = [];
    const walk = (v: unknown): void => void (typeof v === 'string' ? texts.push(v) : v && typeof v === 'object' && Object.values(v).forEach(walk));
    walk(all);
    expect(texts.length).toBeGreaterThan(50);
    expect(texts.filter((s) => readWatching(s, none))).toEqual([]);
  });
});
