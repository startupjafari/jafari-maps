import type { Language } from '@jafari/maps';
import { date, num } from './plural';
import type { Dict } from './ru';

const NB = '\u00A0';

export const makeFormat = (l: Language, u: Dict['units']) => ({
  distance(m: number): string {
    if (m < 995) return `${num(l, m < 100 ? Math.round(m) : Math.round(m / 10) * 10)}${NB}${u.m}`;
    const km = m / 1000;
    return `${num(l, km, km < 9.95 ? 1 : 0)}${NB}${u.km}`;
  },
  /** For the ruler: as exact as a click on the map can be. */
  length(m: number): string {
    return m < 1000 ? `${num(l, m, m < 100 ? 1 : 0)}${NB}${u.m}` : `${num(l, m / 1000, m < 100_000 ? 3 : 1)}${NB}${u.km}`;
  },
  area(m2: number): string {
    if (m2 < 10_000) return `${num(l, m2, m2 < 100 ? 1 : 0)}${NB}${u.m2}`;
    if (m2 < 1e6) return `${num(l, m2 / 1e4, 2)}${NB}${u.ha}`;
    return `${num(l, m2 / 1e6, m2 < 1e8 ? 3 : 0)}${NB}${u.km2}`;
  },
  duration(s: number): string {
    const min = Math.max(1, Math.round(s / 60));
    if (min < 60) return `${min}${NB}${u.min}`;
    const h = Math.floor(min / 60);
    if (h < 24) return min % 60 ? `${h}${NB}${u.h} ${min % 60}${NB}${u.min}` : `${h}${NB}${u.h}`;
    const d = Math.floor(h / 24);
    return h % 24 ? `${d}${NB}${u.d} ${h % 24}${NB}${u.h}` : `${d}${NB}${u.d}`;
  },
  number: (v: number, digits = 0) => num(l, v, digits),
  date: (v: string | number, time = false) => date(l, v, time),
});
