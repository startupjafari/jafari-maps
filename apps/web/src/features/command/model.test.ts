import type { LngLat } from '@jafari/maps';
import { describe, expect, it } from 'vitest';
import { addPage, arrived, asMarks, boxParam, crossesDateLine, follow, readAlerts, readEventMarks, readFeed, readNear, readSummary, readWatches } from './model';

const event = (over: object = {}) => ({ source: 'usgs-earthquakes', object: 'us1', kind: 'earthquake', severity: 'critical', value: 6.1, names: { en: 'Near Almaty', de: 'x', ru: 5 }, at: '2026-12-25T06:00:00Z', position: [77, 43], observed: null, status: 'fresh', also: [{ source: 'emsc-earthquakes', object: '2' }, 7], ...over });
const feed = (ids: string[], next: string | null = null) => readFeed({ events: ids.map((object, i) => event({ object, at: `2026-12-25T0${9 - i}:00:00Z` })), next, now: '2026-12-25T10:00:00Z' });

describe('answers about events', () => {
  it('are read, and what does not fit is left out', () => {
    const f = readFeed({ events: [event(), event({ kind: 'war' }), event({ severity: 'high' }), event({ position: [200, 0] }), event({ at: 'soon' }), null], next: 'x', now: '2026-12-25T10:00:00Z' });
    expect(f).toMatchObject({ next: 'x', now: Date.UTC(2026, 11, 25, 10) });
    expect(f.events).toHaveLength(1);
    expect(f.events[0]).toMatchObject({ id: 'usgs-earthquakes/us1', level: 'critical', names: { en: 'Near Almaty' }, observed: null, also: [{ source: 'emsc-earthquakes', object: '2' }] });
    expect(readFeed(null).events).toEqual([]);
  });
  it('are asked for over the 180th meridian in one box', () => {
    expect(boxParam([170, -10, 190, 95])).toBe('170,-10,-170,90');
    expect(boxParam([530, 0, 550.5, 10])).toBe('170,0,-169.5,10');
    expect(boxParam([-200, -80, 200, 80])).toBe('-180,-80,180,80');
  });
  it('make one list page by page, and a new first page does not lose the older ones', () => {
    const names = (p: { events: { object: string }[] }) => p.events.map((e) => e.object).join('');
    const at = (object: string, hour: number) => event({ object, at: `2026-12-25T0${hour}:00:00Z` });
    const page = (events: object[], next: string | null) => readFeed({ events, next, now: 0 });
    const one = follow(null, page([at('a', 9), at('b', 8)], 'b'));
    const two = addPage(one, page([at('b', 8), at('c', 7), at('d', 6)], 'd'));
    expect([names(two), two.next]).toEqual(['abcd', 'd']);
    const later = follow(two, page([at('n', 9), at('a', 9)], 'a'));
    // `a` goes before `n` in the order of the server only by its name: what the server says first stays first.
    expect([names(later), later.next]).toEqual(['nabcd', 'd']);
    // Nothing in common: there may be a hole.
    expect(follow(two, page([at('x', 9), at('y', 9)], 'y'))).toMatchObject({ next: 'y', events: { length: 2 } });
    expect(names(follow(two, page([at('a', 9)], null)))).toBe('a');
  });
  it('on the map are lone or counted by level', () => {
    const m = readEventMarks({ marks: [{ at: [77, 43], n: 1, event: event() }, { at: [10, 5], n: 7, bounds: [9, 4, 11, 6], by: { info: 6, critical: 1 } }, { at: [0, 0], n: 1 }, { at: [500, 0], n: 3 }], grid: { zoom: 3, among: 2 }, now: '2026-12-25T10:00:00Z' });
    expect(m.marks.map((x) => [x.n, x.by.critical, x.event?.object ?? null])).toEqual([[1, 1, 'us1'], [7, 1, null]]);
    expect(asMarks(m.marks, { info: 1, warning: 2, critical: 3 })).toMatchObject([{ id: 'usgs-earthquakes/us1', category: 'critical', size: 3 }, { id: null, bounds: [9, 4, 11, 6], by: { info: 6 } }]);
    expect(readEventMarks(null)).toMatchObject({ marks: [], grid: { zoom: 0, among: 1 } });
  });
  it('tell what has come, but not on the first look', () => {
    expect(arrived(null, feed(['a']).events)).toEqual([]);
    expect(arrived(new Set(['usgs-earthquakes/a']), feed(['a', 'b']).events).map((e) => e.object)).toEqual(['b']);
    // `b` is of eight o'clock: before what the first look has reached.
    expect(arrived(new Set(), feed(['a', 'b']).events, Date.UTC(2026, 11, 25, 9)).map((e) => e.object)).toEqual(['a']);
  });
});

it('summaries keep a kind without events', () => {
  const s = (n: number) => readSummary({ kinds: { earthquake: { info: n, warning: 1, critical: 0 }, alien: {} }, sources: [{ id: 'x', kind: 'earthquake', status: 'stale', enabled: true, version: 4, fetched: '2026-12-25T06:00:00Z', rule: { prop: 'mag', names: {}, unit: null, steps: [[0, 'info'], [4.5, 'warning'], ['a', 'info'], [6, 'huge']] }, counts: { info: n }, license: 'LicenseRef-USGS', attribution: 'USGS' }, { id: 'y' }], now: 0 });
  const both = s(5);
  expect(both.kinds).toEqual({ earthquake: { info: 5, warning: 1, critical: 0 } });
  expect(both.sources).toHaveLength(1);
  expect(both.sources[0]).toMatchObject({ loaded: true, license: 'USGS', counts: { info: 5, warning: 0 }, rule: { steps: [[0, 'info'], [4.5, 'warning']] } });
});

it('rules and alerts are read', () => {
  const rules = readWatches([{ id: 'r', name: 'n', kinds: ['fire', 'x', 'earthquake'], severity: 'warning', area: { layer: 'l', radius_km: 5 }, enabled: true, author: 'a', layer_missing: true, skipped: 3 }, { id: 'p', name: '', kinds: [], severity: 'info', area: { polygon: [[1, 2], [3, 4], 'x'] } }]);
  expect(rules[0]).toMatchObject({ kinds: ['earthquake', 'fire'], area: { layer: 'l', radius_km: 5 }, layerMissing: true, skipped: 3 });
  expect(rules[1]).toMatchObject({ area: { polygon: [[1, 2], [3, 4]] }, enabled: false });
  const { alerts, open } = readAlerts({ open: 2, alerts: [{ ...event(), id: 'a1', watch: { id: 'r', name: null }, opened: '2026-12-25T07:00:00Z', raised: null, ended: null, acknowledged: { at: '2026-12-25T08:00:00Z', by: 'admin' } }], next: 5, now: '2026-12-25T10:00:00Z' });
  expect(open).toBe(2);
  expect(alerts[0]).toMatchObject({ alert: 'a1', id: 'usgs-earthquakes/us1', watch: '', raised: null, acked: { by: 'admin' } });
});

it('what is near is read', () => {
  expect(readNear({ layers: [{ id: 'health', origin: 'map', name: null, count: 40, objects: [{ id: null, name: null, category: 'hospital', position: [77, 43], distance_km: 1.2 }, {}] }], partial: true, more_layers: false })).toEqual({ partial: true, more: false, layers: [{ id: 'health', origin: 'map', name: '', count: 40, objects: [{ name: '', category: 'hospital', position: [77, 43], km: 1.2 }] }] });
});

it('an area over the 180th meridian is found', () => {
  const ring = (...x: number[]): LngLat[] => x.map((v, i) => [v, i]);
  expect(crossesDateLine(ring(170, -170, 175))).toBe(true);
  expect(crossesDateLine(ring(-60, 60, 0))).toBe(false);
});
