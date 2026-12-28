import type { BuildingColors, Theme } from '@jafari/maps';
import type { Use } from '../../i18n/buildings';

/** As `geobuild::tiles` reads them, so that the card and the map say the same. */
const LEVEL = 3;
function number(raw: string | undefined): number | null {
  const m = /^\s*(-?\d+(?:[.,]\d+)?)\s*(m|м|ft|')?\s*$/.exec(raw ?? '');
  if (!m) return null;
  return Number(m[1]!.replace(',', '.')) * (m[2] === 'ft' || m[2] === "'" ? 0.3048 : 1);
}
const real = (v: number | null) => (v !== null && v > 0 && v < 1000 ? v : null);

/** `given`: the data has it; it does not say how it was measured. */
export type Height = { from: 'given' | 'levels'; metres: number } | { from: 'unknown' };

export function heightOf(a: Record<string, string>): Height {
  const own = number(a.height);
  // A height that is not real is not replaced by a count: the map does not do it either.
  if (own !== null) return real(own) === null ? { from: 'unknown' } : { from: 'given', metres: own };
  const levels = number(a['building:levels']);
  const counted = real(levels === null ? null : levels * LEVEL);
  return counted === null ? { from: 'unknown' } : { from: 'levels', metres: counted };
}

/** Metres between the ground and the lowest part of a building that hangs. */
export function bottomOf(a: Record<string, string>): number | null {
  const own = number(a.min_height);
  if (own !== null) return real(own);
  const levels = number(a['building:min_level']);
  return real(levels === null ? null : levels * LEVEL);
}

const SAME: Readonly<Record<string, Use>> = {
  detached: 'house',
  semidetached_house: 'house',
  terrace: 'house',
  bungalow: 'house',
  garages: 'garage',
  hut: 'shed',
  cathedral: 'church',
  chapel: 'church',
  temple: 'religious',
  synagogue: 'religious',
  civic: 'public',
  sports_hall: 'sports',
  sports_centre: 'sports',
  stadium: 'sports',
  farm_auxiliary: 'farm',
  barn: 'farm',
  cowshed: 'farm',
  factory: 'industrial',
  manufacture: 'industrial',
  transportation: 'train_station',
};

/** `building=apartments`: a use with a name, a word of the data without one, or `null` for `building=yes`. */
export function useOf(kind: string | undefined, uses: Readonly<Record<Use, string>>): string | null {
  const m = /^building(?::part)?=(.+)$/.exec(kind ?? '');
  const v = m?.[1];
  if (!v || v === 'yes' || v === 'no') return null;
  const key = SAME[v] ?? v;
  return Object.hasOwn(uses, key) ? uses[key as Use] : v.replace(/_/g, ' ').slice(0, 60);
}

export const isBuilding = (data: { class: string; attrs: Record<string, string> }) =>
  data.class === 'building' || data.class === 'building_part' || /^building/.test(data.attrs.kind ?? '');

/** Metres where the steps begin: about 4, 7, 10, 17 and 33 storeys. */
export const STEPS = [0, 12, 20, 30, 50, 100] as const;
// One ramp; the high ones stand out from the map in both themes.
const RAMP = ['#f3d98b', '#eeb063', '#e08354', '#c4565f', '#983a6b', '#5f2a63'];
const COLORS: Readonly<Record<Theme, BuildingColors>> = {
  light: { steps: STEPS.map((from, i) => ({ from, color: RAMP[i]! })), unknown: '#b9bfca' },
  dark: { steps: STEPS.map((from, i) => ({ from, color: RAMP[STEPS.length - 1 - i]! })), unknown: '#5b6475' },
};
export const heightColors = (theme: Theme) => COLORS[theme];
