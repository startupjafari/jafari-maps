import { expect, it } from 'vitest';
import { kindsAfter } from '../features/sky/store';
import { ownerName, siteName } from '../i18n/flyers';
import { fixOf, orbital, readFacts, readSatellites, readSight, title } from './flyers';
import { parse, serialize } from './nav';

it('reads the list of satellites and leaves out a broken row', () => {
  const s = readSatellites({ fetched: '2026-12-25T05:00:00Z', kinds: ['other', 'station'], names: ['A', 'ISS (ZARYA)'], kind: [0, 1], orbits: [[1, 'x'], [25544, 1, 15.5, 0.0005, 51.6, 247, 130, 325, 0.0001]] });
  expect(s.all.map((x) => [x.id, x.name, x.kind, x.orbit.motion])).toEqual([[25544, 'ISS (ZARYA)', 'station', 15.5]]);
  expect(s.byId.get(25544)?.orbit.key).toBe(25544);
  expect(s.fetched).toBe(Date.parse('2026-12-25T05:00:00Z'));
  expect(readSatellites(null).all).toEqual([]);
  expect(readFacts({ apogee: 421, perigee_height: 413, owner: 'ISS' })).toMatchObject({ apogee: 421, perigee: 413, owner: 'ISS', site: null });
});

it('reads aircraft and does not invent what was not heard', () => {
  const v = readSight({ aircraft: [{ id: '3c6444', key: 3957828, time: 10, lon: 8, lat: 50, flight: ' DLH4AB ', ground: false }, { id: 'x' }], cells: 4, unknown: 1, next: 0, spent: false });
  expect(v.aircraft).toHaveLength(1);
  expect(v.next).toBe(2);
  const a = v.aircraft[0]!;
  expect([title(a), a.altitude, a.model]).toEqual(['DLH4AB', null, null]);
  expect(title({ ...a, flight: null })).toBe('3C6444');
  expect(fixOf({ ...a, ground: true, altitude: 90, climb: 3 }, '#fff')).toMatchObject({ altitude: 0, climb: 0, speed: 0 });
});

it('names owners and launch sites in three languages', () => {
  expect([ownerName('KAZ', 'kk'), ownerName('KAZ', 'ru'), ownerName('SES', 'en'), ownerName('TBD', 'ru')]).toEqual(['Қазақстан', 'Казахстан', 'SES', null]);
  expect([siteName('TYMSC', 'ru'), siteName('NEW', 'ru'), siteName(null, 'ru')]).toEqual(['Байконур, Казахстан', 'NEW', null]);
});

it('keeps what flies in the address', () => {
  for (const hash of ['#fly=satellites,aircraft', '#fly=satellites&p=flyer&fo=satellite/25544', '#fly=aircraft&p=flyer&fo=aircraft/3c6444', '#fly=satellites,aircraft,ships&p=flyer&fo=ship/230679000']) expect(serialize(parse(hash))).toBe(hash);
  expect(parse('#fo=aircraft/3c6444').panel).toBe('flyer');
  for (const bad of ['#p=flyer', '#p=flyer&fo=satellite/x', '#p=flyer&fo=aircraft/<b>', '#p=flyer&fo=ship/12', '#fly=birds']) expect(parse(bad)).toMatchObject({ panel: null, flyer: null, sky: { satellites: false, aircraft: false, ships: false } });
});

it('gives the speed along the orbit', () => {
  expect(orbital(420_000, 15.49) * 3.6).toBeCloseTo(27_580, -2);
  expect(orbital(35_786_000, 1.0027) * 3.6).toBeCloseTo(11_070, -2);
});

it('a press on a kind leaves only it, then adds and takes away', () => {
  const one = kindsAfter([], 'station');
  expect(one).toEqual(['kazakhstan', 'navigation', 'weather', 'internet', 'other']);
  expect(kindsAfter(one, 'weather')).toEqual(['kazakhstan', 'navigation', 'internet', 'other']);
  expect(kindsAfter(one, 'station')).toEqual([]);
});
