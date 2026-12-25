import type { LngLat } from '@jafari/maps';
import { describe, expect, it } from 'vitest';
import { arrived, crossesDateLine, joinFeeds, joinSummaries, readAlerts, readFeed, readNear, readSummary, readWatches } from './model';

const event = (over: object = {}) => ({ source: 'usgs-earthquakes', object: 'us1', kind: 'earthquake', severity: 'critical', value: 6.1, names: { en: 'Near Almaty', de: 'x', ru: 5 }, at: '2026-12-25T06:00:00Z', position: [77, 43], observed: null, status: 'fresh', also: [{ source: 'emsc-earthquakes', object: '2' }, 7], ...over });
const feed = (ids: string[], next: string | null = null) => readFeed({ events: ids.map((object, i) => event({ object, at: `2026-12-25T0${9 - i}:00:00Z` })), next, now: '2026-12-25T10:00:00Z' });

describe('answers about events', () => {
  it('are read, and what does not fit is left out', () => {
    const f = readFeed({ events: [event(), event({ kind: 'war' }), event({ severity: 'high' }), event({ position: [200, 0] }), event({ at: 'soon' }), null], next: 'x', now: '2026-12-25T10:00:00Z' });
    expect(f).toMatchObject({ more: true, now: Date.UTC(2026, 11, 25, 10) });
    expect(f.events).toHaveLength(1);
    expect(f.events[0]).toMatchObject({ id: 'usgs-earthquakes/us1', level: 'critical', names: { en: 'Near Almaty' }, observed: null, also: [{ source: 'emsc-earthquakes', object: '2' }] });
    expect(readFeed(null).events).toEqual([]);
  });
  it('from both sides of the 180th meridian make one list, newest first', () => {
    const f = joinFeeds(feed(['a', 'b', 'c']), feed(['a', 'd']), 3);
    expect(f.events.map((e) => e.object)).toEqual(['a', 'b', 'd']);
    expect(f.more).toBe(true);
    expect(joinFeeds(feed(['a']), feed(['b']), 3).more).toBe(false);
  });
  it('tell what has come, but not on the first look', () => {
    expect(arrived(null, feed(['a']).events)).toEqual([]);
    expect(arrived(new Set(['usgs-earthquakes/a']), feed(['a', 'b']).events).map((e) => e.object)).toEqual(['b']);
  });
});

it('summaries keep a kind without events and add up over the 180th meridian', () => {
  const s = (n: number) => readSummary({ kinds: { earthquake: { info: n, warning: 1, critical: 0 }, alien: {} }, sources: [{ id: 'x', kind: 'earthquake', status: 'stale', enabled: true, version: 4, fetched: '2026-12-25T06:00:00Z', rule: { prop: 'mag', names: {}, unit: null, steps: [[0, 'info'], [4.5, 'warning'], ['a', 'info'], [6, 'huge']] }, counts: { info: n }, license: 'LicenseRef-USGS', attribution: 'USGS' }, { id: 'y' }], now: 0 });
  const both = joinSummaries(s(2), s(3));
  expect(both.kinds).toEqual({ earthquake: { info: 5, warning: 2, critical: 0 } });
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
