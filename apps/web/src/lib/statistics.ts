import type { LngLat } from '@jafari/maps';
import { api } from './api';
import { type Names, webLink } from './catalog';
import type { LayerChoice } from './nav';
import { timeOf } from './freshness';
import { isLngLat, isObject } from './storage';

/** Official statistics by territories: docs/API.md, "Statistics". */
export const PERIODS = ['start', 'year', 'end', 'school', 'unknown'] as const;
export type Period = (typeof PERIODS)[number];
/** What is on the map: the regions or their districts, in both cases with the cities of republican significance. */
export type Level = 'region' | 'district';

export interface Indicator {
  id: string;
  names: Names;
  unit: string;
  decimals: number;
  period: Period;
  about: Names;
  /** The page of the table on the site of the Bureau. */
  page: string | null;
  /** A count that adds up to the whole country, not a rate. */
  total: boolean;
  /** Counted by the server, not published by the source. */
  derived: boolean;
  years: number[];
  levels: string[];
}
export interface Territory {
  code: string;
  level: 'country' | 'region' | 'city' | 'district';
  parent: string | null;
  names: Names;
  at: LngLat;
  /** Square kilometres. */
  area: number | null;
  /** By indicator, in the order of its years. */
  values: Record<string, (number | null)[]>;
}
export interface Statistics {
  indicators: Indicator[];
  units: Territory[];
  fetched: number | null;
  /** Whose borders and areas these are. */
  borders: string;
}

const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.filter(isObject) : []);
const text = (v: unknown) => (typeof v === 'string' ? v : '');
const number = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const names = (v: unknown): Names =>
  isObject(v) ? Object.fromEntries(Object.entries(v).filter((e): e is [string, string] => ['kk', 'ru', 'en'].includes(e[0]) && typeof e[1] === 'string')) : {};
const LEVELS = ['country', 'region', 'city', 'district'] as const;

export function readStatistics(v: unknown): Statistics {
  const o = isObject(v) ? v : {};
  const indicators = list(o.indicators).flatMap((i): Indicator[] => {
    const years = Array.isArray(i.years) ? i.years.filter((y): y is number => Number.isInteger(y)) : [];
    if (!text(i.id) || !years.length) return [];
    return [
      {
        id: text(i.id),
        names: names(i.names),
        unit: text(i.unit),
        decimals: Math.min(6, Math.max(0, Math.trunc(number(i.decimals) ?? 0))),
        period: PERIODS.find((p) => p === i.period) ?? 'unknown',
        about: names(i.about),
        page: webLink(i.page),
        total: i.total === true,
        derived: isObject(i.derived),
        years,
        levels: Array.isArray(i.levels) ? i.levels.filter((l) => typeof l === 'string') : [],
      },
    ];
  });
  const units = list(o.units).flatMap((u): Territory[] => {
    const level = LEVELS.find((l) => l === u.level);
    if (!level || !isLngLat(u.at) || !text(u.code)) return [];
    const values = isObject(u.values) ? Object.fromEntries(Object.entries(u.values).map(([k, a]) => [k, Array.isArray(a) ? a.map(number) : []])) : {};
    return [{ code: text(u.code), level, parent: text(u.parent) || null, names: names(u.names), at: u.at, area: number(u.area), values }];
  });
  const map = isObject(o.map) ? o.map : {};
  // The dataset has other sources too; its administrative borders are those of OpenStreetMap.
  const said = list(map.sources).map((s) => text(s.attribution)).filter(Boolean);
  const osm = said.filter((s) => /openstreetmap/i.test(s));
  return { indicators, units, fetched: timeOf(isObject(o.source) ? o.source.fetched : null), borders: (osm.length ? osm : said).join(', ') };
}

/** Polygons by the code of the territory. */
export type Borders = Record<string, LngLat[][][]>;
export function readBorders(v: unknown): Borders {
  const out: Borders = {};
  for (const f of list(isObject(v) ? v.features : null)) {
    const g = isObject(f.geometry) ? f.geometry.coordinates : null;
    if (typeof f.id !== 'string' || !Array.isArray(g)) continue;
    const good = g.filter((p): p is LngLat[][] => Array.isArray(p) && p.length > 0 && p.every((r) => Array.isArray(r) && r.length > 3 && r.every(isLngLat)));
    if (good.length) out[f.id] = good;
  }
  return out;
}

const path = (source: string, dataset: string, rest = '') => `/statistics/${encodeURIComponent(source)}${rest}?${new URLSearchParams({ dataset })}`;
export const getStatistics = (source: string, dataset: string, signal?: AbortSignal) => api<unknown>(path(source, dataset), { signal }).then(readStatistics);
export const getBorders = (source: string, dataset: string, signal?: AbortSignal) => api<unknown>(path(source, dataset, '/borders'), { signal }).then(readBorders);

export const valueOf = (u: Territory, i: Indicator, year: number): number | null => u.values[i.id]?.[i.years.indexOf(year)] ?? null;
/** The newest value of a territory: tables end in different years. */
export function newest(u: Territory, i: Indicator): { year: number; value: number } | null {
  for (let n = i.years.length - 1; n >= 0; n--) {
    const value = u.values[i.id]?.[n];
    if (value != null) return { year: i.years[n]!, value };
  }
  return null;
}
export const onLevel = (u: Territory, l: Level) => u.level === 'city' || u.level === l;

export interface Picked {
  indicator: Indicator;
  year: number;
  level: Level;
}
/** What the choice of the layer in the address means: `density.y2025.district`, any part may be missing or unknown. */
export function picked(s: Statistics, choice: LayerChoice | undefined): Picked | null {
  const parts = Array.isArray(choice) ? (choice as readonly string[]) : [];
  const indicator = s.indicators.find((i) => parts.includes(i.id)) ?? s.indicators.find((i) => i.id === 'density') ?? s.indicators[0];
  if (!indicator) return null;
  const asked = parts.map((p) => /^y(\d{4})$/.exec(p)?.[1]).find(Boolean);
  const years = indicator.years;
  const level: Level = parts.includes('district') && indicator.levels.includes('district') ? 'district' : 'region';
  return { indicator, year: asked && years.includes(Number(asked)) ? Number(asked) : years.at(-1)!, level };
}
/** The newest year is not written: the address then follows the data. */
export const choiceOf = (p: Picked): string[] => [p.indicator.id, ...(p.year === p.indicator.years.at(-1) ? [] : [`y${p.year}`]), ...(p.level === 'district' ? ['district'] : [])];

export interface Ranked {
  unit: Territory;
  value: number;
  /** Equal values have one place. */
  place: number;
  class: number;
}
export interface Class {
  min: number;
  max: number;
  count: number;
}
export const CLASSES = 5;

/** Territories by value, and up to five classes of about equal size. Bounds of a class are values that do occur, equal values are never split. */
export function rank(s: Statistics, p: Picked): { ranked: Ranked[]; missing: Territory[]; classes: Class[] } {
  const here = s.units.filter((u) => onLevel(u, p.level));
  const round = 10 ** p.indicator.decimals;
  const ranked = here
    .flatMap((unit) => {
      const v = valueOf(unit, p.indicator, p.year);
      // As it is shown: territories that look equal are equal.
      return v === null ? [] : [{ unit, value: Math.round(v * round) / round, place: 0, class: 0 }];
    })
    .sort((a, b) => b.value - a.value || (a.unit.code < b.unit.code ? -1 : 1));
  ranked.forEach((r, i) => (r.place = i && ranked[i - 1]!.value === r.value ? ranked[i - 1]!.place : i + 1));
  const classes: Class[] = [];
  const up = [...ranked].reverse();
  up.forEach((r, i) => {
    const last = classes.at(-1);
    if (last && (last.max === r.value || i < Math.ceil((up.length * classes.length) / CLASSES))) {
      last.max = r.value;
      last.count += 1;
    } else classes.push({ min: r.value, max: r.value, count: 1 });
    r.class = classes.length - 1;
  });
  return { ranked, missing: here.filter((u) => valueOf(u, p.indicator, p.year) === null), classes };
}

/** One hue; the end that means "little" is the one near the colour of the land. */
const LIGHT = ['#cce3fd', '#9dc8f7', '#519ced', '#2370cd', '#0e3d7e'];
const DARK = ['#0f4a96', '#257de0', '#6aabf1', '#9dc8f7', '#e3f0fe'];
export function colors(classes: number, theme: 'dark' | 'light'): string[] {
  const ramp = theme === 'dark' ? DARK : LIGHT;
  // Few classes keep the ends of the ramp apart.
  return Array.from({ length: classes }, (_, i) => ramp[classes < 2 ? 2 : Math.round((i * (CLASSES - 1)) / (classes - 1))]!);
}

export type Compared = { is: 'share' | 'more' | 'less'; percent: number } | { is: 'points'; points: number } | { is: 'same' } | null;
/** A count is a share of the country; a rate is above or below it; percent is compared in points. */
export function compared(i: Indicator, value: number, country: number | null): Compared {
  if (country === null) return null;
  if (i.total) return country > 0 ? { is: 'share', percent: (value / country) * 100 } : null;
  if (i.unit === '%') {
    const points = Math.round((value - country) * 10 ** i.decimals) / 10 ** i.decimals;
    return points ? { is: 'points', points } : { is: 'same' };
  }
  if (country <= 0) return null;
  const percent = (value / country - 1) * 100;
  return Math.abs(percent) < 0.5 ? { is: 'same' } : { is: percent > 0 ? 'more' : 'less', percent: Math.abs(percent) };
}
