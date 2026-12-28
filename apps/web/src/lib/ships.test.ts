import { expect, it } from 'vitest';
import { countryName } from '../i18n/countries';
import { shipsDict } from '../i18n/ships';
import { arrival, flagOf, kindOfShip, readSea, SHIP_KINDS, shipFix, shipName } from './ships';

const ship = { mmsi: 230679000, time: 1_798_000_000, lon: 25, lat: 60, speed: 5, course: 90, heading: null, kind: 60, name: 'FINLANDIA' };
const of = (id: string, missing: string | null) => ({ id, names: {}, license: 'x', attribution: id, url: 'https://example.org/', missing });

it('reads ships and why those of the world are missing', () => {
  const v = readSea({ ships: [ship, { mmsi: 1 }, null], total: 40, next: 1, sources: [of('aishub-ships', 'needs_key'), of('digitraffic-ships', null)] });
  expect([v.ships.length, v.total, v.next, v.world, v.sources.map((s) => s.id)]).toEqual([1, 40, 4, 'needs_key', ['digitraffic-ships']]);
  expect(v.ships[0]).toMatchObject({ position: [25, 60], destination: null, draught: null });
  expect(readSea({ sources: [of('aishub-ships', null)] }).world).toBeNull();
  expect(readSea(null)).toMatchObject({ ships: [], world: 'disabled' });
});

it('a ship at anchor does not drift away', () => {
  const [s] = readSea({ ships: [ship] }).ships;
  expect(shipFix(s!, '#fff')).toMatchObject({ key: 230679000, speed: 5, course: 90, heading: null });
  expect(shipFix({ ...s!, speed: 0.1, heading: 20 }, '#fff')).toMatchObject({ speed: 0, course: null, heading: 20 });
  expect(shipName({ ...s!, name: null })).toBe('230679000');
});

it('knows the flag by the number', () => {
  expect([230679000, 436000123, 538001234, 982311234, 306123456, 111232001].map(flagOf)).toEqual(['FI', 'KZ', 'MH', 'FO', null, null]);
  for (let m = 201; m < 800; m++) {
    const code = flagOf(m * 1_000_000);
    if (code) for (const l of ['kk', 'ru', 'en'] as const) expect(countryName(code, l), `${code} ${l}`).not.toBe(code);
  }
});

it('names every kind', () => {
  expect([70, 89, 52, 45, 38, 99, null].map(kindOfShip)).toEqual(['cargo', 'tanker', 'tug', 'fast', 'ship', 'ship', 'ship']);
  for (const d of Object.values(shipsDict)) for (const k of SHIP_KINDS) expect(d.kinds[k]).toBeTruthy();
});

it('puts the arrival into the nearest year', () => {
  const heard = Date.UTC(2026, 11, 26) / 1000;
  expect([arrival('01-03 09:00', heard), arrival('12-20 09:00', heard), arrival(null, heard)]).toEqual([Date.UTC(2027, 0, 3, 9), Date.UTC(2026, 11, 20, 9), null]);
});
