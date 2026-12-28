import { parseColor } from './color.js';
import type { Palette, Theme } from './types.js';

/**
 * What a palette may colour: `c` area or line, `o` outline, `l` label. The engine has the same table; a test in
 * `crates/mapengine/src/style.rs` compares them.
 */
const PARTS = {
  land: 'c',
  forest: 'cl',
  grass: 'c',
  scrub: 'c',
  farmland: 'c',
  wetland: 'c',
  sand: 'c',
  rock: 'c',
  glacier: 'cl',
  park: 'cl',
  nature_reserve: 'cl',
  garden: 'c',
  pitch: 'c',
  cemetery: 'cl',
  residential: 'c',
  commercial: 'c',
  industrial: 'c',
  military: 'cl',
  education: 'c',
  hospital_area: 'c',
  parking_area: 'c',
  pedestrian_area: 'c',
  ocean: 'cl',
  lake: 'cl',
  river_area: 'c',
  reservoir: 'cl',
  pool: 'c',
  river: 'cl',
  canal: 'cl',
  stream: 'cl',
  ditch: 'c',
  dam: 'c',
  building: 'co',
  building_part: 'co',
  motorway: 'col',
  trunk: 'col',
  primary: 'col',
  secondary: 'col',
  tertiary: 'col',
  unclassified: 'col',
  residential_road: 'col',
  living_street: 'col',
  service: 'col',
  track: 'c',
  pedestrian: 'col',
  footway: 'cl',
  cycleway: 'c',
  path: 'c',
  steps: 'c',
  motorway_link: 'co',
  trunk_link: 'co',
  primary_link: 'co',
  secondary_link: 'co',
  tertiary_link: 'co',
  road_construction: 'c',
  ferry: 'c',
  railway: 'co',
  railway_yard: 'co',
  subway: 'c',
  tram: 'c',
  light_rail: 'co',
  aerialway: 'c',
  runway: 'c',
  taxiway: 'c',
  apron: 'c',
  aerodrome: 'c',
  country_border: 'c',
  region_border: 'c',
  district_border: 'c',
  country: 'l',
  region: 'l',
  district: 'l',
  city: 'l',
  town: 'l',
  village: 'l',
  hamlet: 'l',
  suburb: 'l',
  neighbourhood: 'l',
  locality: 'l',
  peak: 'l',
  mountain_pass: 'l',
  food: 'l',
  cafe: 'l',
  bar: 'l',
  shop: 'l',
  supermarket: 'l',
  mall: 'l',
  market: 'l',
  pharmacy: 'l',
  hospital: 'l',
  clinic: 'l',
  school: 'l',
  kindergarten: 'l',
  university: 'l',
  library: 'l',
  bank: 'l',
  atm: 'l',
  post: 'l',
  government: 'l',
  police: 'l',
  fire_station: 'l',
  embassy: 'l',
  office: 'l',
  hotel: 'l',
  attraction: 'l',
  museum: 'l',
  monument: 'l',
  viewpoint: 'l',
  theatre: 'l',
  cinema: 'l',
  stadium: 'l',
  sport: 'l',
  park_poi: 'l',
  mosque: 'l',
  church: 'l',
  worship: 'l',
  fuel: 'l',
  charging: 'l',
  parking: 'l',
  car_service: 'l',
  bus_stop: 'l',
  bus_station: 'l',
  train_station: 'l',
  subway_station: 'l',
  airport: 'l',
  toilets: 'l',
  drinking_water: 'l',
  camp: 'l',
  poi_other: 'l',
  house_number: 'l',
  crater: 'l',
  mare: 'l',
  mons: 'l',
  vallis: 'l',
  rima: 'l',
  rupes: 'l',
  lacus: 'l',
  sinus: 'l',
  palus: 'l',
  oceanus: 'l',
  planitia: 'l',
  dorsum: 'l',
  catena: 'l',
  promontorium: 'l',
  planet_feature: 'l',
  landing_site: 'l',
  rover_track: 'cl',
  sky: 'c',
  space: 'c',
  halo: 'c',
  building_wall: 'c',
  contour: 'c',
} as const;

export type PaletteName = keyof typeof PARTS;
export const PALETTE_NAMES = Object.freeze(Object.keys(PARTS)) as readonly PaletteName[];

/** Names, parts (0 colour, 1 outline, 2 label) and `0xRRGGBB` for the engine. */
export interface FlatPalette {
  names: string[];
  parts: Uint8Array;
  colors: Uint32Array;
}

const KEYS = { color: 'c', outline: 'o', label: 'l' } as const;

function rgb(text: unknown, where: string): number {
  if (typeof text !== 'string') throw new TypeError(`${where}: a colour is a string such as #1a2b3c`);
  const [r, g, b, a] = parseColor(text);
  if (a !== 1) throw new TypeError(`${where}: colours of a palette are opaque, use setGroupOpacity`);
  return [r!, g!, b!].reduce((n, v) => n * 256 + Math.round(v * 255), 0);
}

/** Checks every name and colour before anything reaches the map. */
export function flattenPalette(p: Palette | undefined): FlatPalette {
  const names: string[] = [];
  const parts: number[] = [];
  const colors: number[] = [];
  for (const [name, entry] of Object.entries(p ?? {})) {
    if (entry === undefined) continue;
    if (!Object.hasOwn(PARTS, name)) throw new TypeError(`Unknown palette name: ${name}`);
    const has: string = PARTS[name as PaletteName];
    if (typeof entry !== 'string' && (typeof entry !== 'object' || entry === null)) throw new TypeError(`${name}: a colour or its parts are expected`);
    const list = typeof entry === 'string' ? { color: entry } : entry;
    for (const [key, text] of Object.entries(list)) {
      if (text === undefined) continue;
      if (!Object.hasOwn(KEYS, key)) throw new TypeError(`Unknown part of ${name}: ${key}`);
      let part: string = KEYS[key as keyof typeof KEYS];
      // Something that is only a label has one colour.
      if (part === 'c' && !has.includes('c')) part = 'l';
      if (!has.includes(part)) throw new TypeError(`${name} has no ${key}`);
      names.push(name);
      parts.push('col'.indexOf(part));
      colors.push(rgb(text, `${name}.${key}`));
    }
  }
  return { names, parts: Uint8Array.from(parts), colors: Uint32Array.from(colors) };
}

export function flattenPalettes(p: Partial<Record<Theme, Palette>> | null | undefined): Record<Theme, FlatPalette> {
  for (const k of Object.keys(p ?? {})) if (k !== 'dark' && k !== 'light') throw new TypeError(`Unknown theme: ${k}`);
  return { dark: flattenPalette(p?.dark), light: flattenPalette(p?.light) };
}
