import { describe, expect, it } from 'vitest';
import type { Hit } from '../../lib/api';
import { nameSpot } from './site-name';

const hit = (cls: string, name: string, address: string, distance: number) => ({ id: name, class: cls, name, address, position: [distance, 0], distance, score: 1, bbox: null }) as unknown as Hit;
const by = (n: string) => `рядом ${n}`;

describe('names of places', () => {
  it('the district and the street', () => {
    expect(nameSpot([hit('market', '23/5', 'Жетысуский район, Алматы', 39), hit('building', 'улица Потанина 206', 'Турксибский район, Алматы', 60)], 'Алматы', by)).toEqual({ name: 'Турксибский район, улица Потанина 206', at: [60, 0] });
    expect(nameSpot([hit('house_number', 'Provinzstraße 103', 'Берлин', 6)], 'Берлин', by)?.name).toBe('Provinzstraße 103');
    expect(nameSpot([hit('building', 'улица Женис 78', 'Кокшетау', 0), hit('shop', 'Хлеб', 'Кокшетау, Акмолинская область', 9)], 'Кокшетау', by)?.name).toBe('улица Женис 78');
  });
  it('a road is told with the district of its neighbours', () => {
    expect(nameSpot([hit('primary', 'Северное кольцо', 'Алматы', 30), hit('shop', 'Серебро', 'Жетысуский район, Алматы', 50)], 'Алматы', by)?.name).toBe('Жетысуский район, Северное кольцо');
  });
  it('what stands there where streets have no names', () => {
    expect(nameSpot([hit('clinic', '土屋医院', 'Тосима, Токио', 52)], 'Токио', by)?.name).toBe('Тосима, рядом 土屋医院');
  });
  it('is not of the next town', () => {
    expect(nameSpot([hit('building', 'улица Абая 1', 'Талгар', 10)], 'Алматы', by)).toBeNull();
    expect(nameSpot([], 'Алматы', by)).toBeNull();
  });
});
