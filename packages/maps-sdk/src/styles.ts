import { type FlatPalette, type PaletteName, flattenPalette } from './palette.js';
import type { MapStyle, Palette, PaletteEntry, Relief, Theme } from './types.js';

/** What a style is besides its colours. */
export interface StyleFacts {
  theme: Theme;
  /** Shown while the style is on, where the dataset has heights. */
  relief: Partial<Pick<Relief, 'shading' | 'contours'>>;
  /** Made for a picture of the ground below its lines: without one the ground has a plain colour. */
  picture: boolean;
}
export interface StyleSheet extends StyleFacts {
  palette: FlatPalette;
}

/** Labels that share a colour. */
const TEXT = {
  country: ['country'],
  region: ['region'],
  district: ['district'],
  city: ['city'],
  town: ['town', 'village', 'crater'],
  area: ['suburb', 'neighbourhood', 'hamlet', 'locality', 'cemetery', 'military', 'planitia', 'vallis', 'rima', 'rupes', 'dorsum', 'catena', 'planet_feature'],
  water: ['ocean', 'lake', 'reservoir', 'river', 'canal', 'stream', 'glacier', 'oceanus', 'mare', 'sinus', 'lacus', 'palus'],
  green: ['park', 'nature_reserve', 'forest'],
  road: ['motorway', 'trunk', 'primary', 'secondary', 'tertiary', 'unclassified', 'residential_road', 'living_street', 'pedestrian', 'service', 'footway'],
  house: ['house_number'],
  stay: ['peak', 'mountain_pass', 'hotel', 'mons', 'promontorium'],
  shop: ['shop', 'supermarket', 'mall', 'market'],
  food: ['food', 'cafe', 'bar', 'rover_track'],
  care: ['hospital', 'clinic', 'pharmacy', 'fire_station'],
  study: ['school', 'kindergarten', 'university', 'library'],
  money: ['bank', 'atm', 'drinking_water'],
  civic: ['post', 'government', 'police', 'embassy', 'office', 'fuel', 'parking', 'car_service', 'toilets', 'poi_other'],
  culture: ['attraction', 'museum', 'monument', 'theatre', 'cinema', 'mosque', 'church', 'worship', 'landing_site'],
  nature: ['viewpoint', 'stadium', 'sport', 'park_poi', 'charging', 'camp'],
  transit: ['airport', 'train_station', 'subway_station', 'bus_station', 'bus_stop'],
} as const satisfies Record<string, readonly PaletteName[]>;

type Inks = Record<keyof typeof TEXT, string>;
type Draft = StyleFacts & {
  /** With a contrast of 4.5 or more to the halo and to the ground: test/styles.test.mjs. */
  text: Inks;
  /** A colour, or a line and its edge. */
  colors?: { [name in PaletteName]?: string | readonly [string, string] };
};

const all = <K extends PaletteName>(names: readonly K[], c: string | readonly [string, string]) => Object.fromEntries(names.map((n) => [n, c])) as Record<K, typeof c>;
const WATER = ['lake', 'river_area', 'reservoir', 'river', 'canal', 'stream', 'ditch'] as const;
const STREETS = ['unclassified', 'residential_road', 'living_street', 'service'] as const;
const PATHS = ['track', 'footway', 'path', 'cycleway', 'steps'] as const;
const YARDS = ['commercial', 'education', 'hospital_area', 'parking_area', 'pedestrian_area'] as const;

/** Colours that are not named are those of the theme in the engine, crates/mapengine/src/style.rs. */
const DRAFTS: Record<MapStyle, Draft> = {
  midnight: {
    theme: 'dark',
    relief: {},
    picture: false,
    text: {
      country: '#b9c7e0', region: '#8b9dbe', district: '#8d9ebb', city: '#e9f0fb', town: '#c3cfe2', area: '#8d9db9', water: '#6fa3e0', green: '#6fb59a',
      road: '#a9b8d0', house: '#8b9dbc', stay: '#c9a26a', shop: '#6ca8ff', food: '#e39a57', care: '#f07f86', study: '#a68df3', money: '#5fb9c9',
      civic: '#93a3bf', culture: '#d48bd0', nature: '#5cc09a', transit: '#7f97f9',
    },
  },
  light: {
    theme: 'light',
    relief: {},
    picture: false,
    text: {
      country: '#3b4b68', region: '#566580', district: '#58657d', city: '#16233a', town: '#2b3a54', area: '#56657f', water: '#215899', green: '#2b6c4e',
      road: '#43526b', house: '#58657c', stay: '#835d19', shop: '#2161c1', food: '#9d4e00', care: '#ba313f', study: '#6b4fc6', money: '#006f83',
      civic: '#556581', culture: '#974594', nature: '#04734d', transit: '#425bcd',
    },
  },
  // Lines and names over a picture: pale, with a dark edge. The ground is what remains where the picture has nothing.
  satellite: {
    theme: 'dark',
    relief: {},
    picture: true,
    text: {
      country: '#ffffff', region: '#cfd6dd', district: '#b9c2cb', city: '#ffffff', town: '#f0f3f6', area: '#d5dbe0', water: '#a6d2ff', green: '#b7e3b4',
      road: '#eceff1', house: '#c4ccd3', stay: '#f0cf94', shop: '#9cc8ff', food: '#ffc08a', care: '#ffa3a3', study: '#cdbcff', money: '#93dbe6',
      civic: '#d3dae1', culture: '#f0b4ec', nature: '#9ce0bd', transit: '#b3c2ff',
    },
    colors: {
      halo: '#0a0f14', land: '#1d2621', ocean: '#0b1c30', ...all(WATER, '#0f2540'), space: '#04060a', sky: '#1b2c40',
      forest: '#16281d', grass: '#202b20', scrub: '#242b20', farmland: '#282b21', wetland: '#1a2c2a', sand: '#38332a', rock: '#2c2e2d', glacier: '#465561',
      park: '#1a2f21', nature_reserve: '#1b2a20', garden: '#1d2f22', pitch: '#24382a', residential: '#2a302e', industrial: '#2b2e2e', ...all(YARDS, '#2c3231'),
      building: ['#3b434a', '#59636c'], building_part: ['#3b434a', '#59636c'], building_wall: '#2a3036',
      motorway: ['#f2cd6b', '#3b2e0c'], motorway_link: ['#e6c36a', '#3b2e0c'], trunk: ['#ecd592', '#37301a'], trunk_link: ['#e0cb8c', '#37301a'],
      primary: ['#e9e1cb', '#2c2a22'], primary_link: ['#ddd6c2', '#2c2a22'], secondary: ['#cdccc4', '#22241f'], secondary_link: ['#c2c1ba', '#22241f'],
      tertiary: ['#b4b7b2', '#1c201d'], tertiary_link: ['#abaea9', '#1c201d'], ...all(STREETS, ['#8f9691', '#181c1a']), pedestrian: ['#9b978f', '#181c1a'],
      ...all(PATHS, '#a9a08c'), railway: ['#22282b', '#b3b9bd'], railway_yard: ['#22282b', '#7d8488'],
      country_border: '#ffe9a8', region_border: '#d3d6cf', district_border: '#9aa19b', contour: '#5f6d5c',
    },
  },
  // Two inks and a warning colour: names of roads, places and heights first, shops as quiet as streets.
  tactical: {
    theme: 'dark',
    relief: { shading: true, contours: true },
    picture: false,
    text: {
      country: '#d8e6cf', region: '#8fa287', district: '#899b82', city: '#eef6e6', town: '#c9d8c0', area: '#93a58b', water: '#6fb7bd', green: '#86b483',
      road: '#b3bfa8', house: '#899a81', stay: '#d3b36a', shop: '#9fb39a', food: '#9fb39a', care: '#ff8f7a', study: '#9fb39a', money: '#9fb39a',
      civic: '#d3b36a', culture: '#9fb39a', nature: '#9fb39a', transit: '#8fc0c4',
    },
    colors: {
      halo: '#070a08', land: '#111813', ocean: '#0b2329', ...all(WATER, '#103038'), river_area: '#0c272e', lake: '#0c272e', reservoir: '#0c272e', pool: '#134049',
      space: '#050706', sky: '#16201a',
      forest: '#13201a', grass: '#142018', scrub: '#162018', farmland: '#151d16', wetland: '#10221f', sand: '#1d1e16', rock: '#1a1f1b', glacier: '#2b3a38',
      park: '#152419', nature_reserve: '#121e17', garden: '#152319', pitch: '#1a2b1f', cemetery: '#151e17', military: '#2e1714',
      residential: '#171f19', industrial: '#1c231c', ...all(YARDS, '#1a211b'), runway: '#3c4a3d', taxiway: '#2c382e', apron: '#1b241d', aerodrome: '#161d18',
      building: ['#26302a', '#4a5d4c'], building_part: ['#26302a', '#4a5d4c'], building_wall: '#1a221d',
      motorway: ['#d9a441', '#2b1f08'], motorway_link: ['#c4943c', '#2b1f08'], trunk: ['#b88b3a', '#241a08'], trunk_link: ['#a67e36', '#241a08'],
      primary: ['#8d7a48', '#17150c'], primary_link: ['#7f6e42', '#17150c'], secondary: ['#66684a', '#10120c'], secondary_link: ['#5d5f44', '#10120c'],
      tertiary: ['#4b5442', '#0b0e0b'], tertiary_link: ['#454e3d', '#0b0e0b'], ...all(STREETS, ['#323d33', '#0a0d0a']), pedestrian: ['#2f3931', '#0a0d0a'],
      ...all(PATHS, '#4f5f4c'), road_construction: '#6a4a2c', ferry: '#3f7f86',
      railway: ['#111813', '#7c8d78'], railway_yard: ['#111813', '#4c5a4b'], light_rail: ['#111813', '#7c8d78'], subway: '#5f8f93', tram: '#5f6f5d', aerialway: '#7c8d78', dam: '#4c5a4b',
      country_border: '#ff8a5c', region_border: '#a8683f', district_border: '#5c4a37', contour: '#3b5442',
    },
  },
  // Colours of nature: paper, forest, sand, ice; brown contours and roads that do not outshine the ground.
  terrain: {
    theme: 'light',
    relief: { shading: true, contours: true },
    picture: false,
    text: {
      country: '#4a3b2a', region: '#6a5843', district: '#695844', city: '#2a2118', town: '#47392b', area: '#685843', water: '#0f568a', green: '#316225',
      road: '#5d4d3c', house: '#675847', stay: '#8a4a14', shop: '#235ba0', food: '#944400', care: '#a72f31', study: '#6848a5', money: '#086374',
      civic: '#665948', culture: '#873f81', nature: '#216734', transit: '#3c52b0',
    },
    colors: {
      // White: the names of the contours have a colour of the engine, and it needs the lightest halo.
      halo: '#ffffff', land: '#f3eee0', ocean: '#a3cde6', ...all(WATER, '#94c3df'), river_area: '#a3cde6', lake: '#a3cde6', reservoir: '#a3cde6', pool: '#8cc4e2',
      space: '#dfe7ea', sky: '#d6e6ee',
      forest: '#bcd6a6', grass: '#d8e6bd', scrub: '#d3dcae', farmland: '#efe7c8', wetland: '#c1dccf', sand: '#f2e0b6', rock: '#d8d1c6', glacier: '#e8f4fb',
      park: '#c5deae', nature_reserve: '#dbe8c6', garden: '#cbe0b6', pitch: '#b9d7a4', cemetery: '#d3dfc2', military: '#ecdcd0',
      residential: '#ebe4d6', industrial: '#e4ddd3', ...all(YARDS, '#e8e0d8'), runway: '#cfc8bd', taxiway: '#d8d1c6', apron: '#e0d9ce', aerodrome: '#e6dfd4',
      building: ['#ddd2c4', '#bfb09d'], building_part: ['#ddd2c4', '#bfb09d'], building_wall: '#cbbdab',
      motorway: ['#e2955a', '#a85f2a'], motorway_link: ['#e7a673', '#b06a36'], trunk: ['#ecb47c', '#b57a41'], trunk_link: ['#efc08f', '#bb8650'],
      primary: ['#f4d59c', '#bd9552'], primary_link: ['#f6dcab', '#c39f62'], secondary: ['#faeac2', '#c4aa77'], secondary_link: ['#fbeecd', '#cab387'],
      tertiary: ['#fffdf5', '#c6b89e'], tertiary_link: ['#fffdf5', '#c6b89e'], ...all(STREETS, ['#fffdf7', '#d2c6b1']), pedestrian: ['#f7f0e6', '#d2c6b1'],
      ...all(PATHS, '#a5825a'), road_construction: '#d9b98a', ferry: '#5a94b8',
      railway: ['#f3eee0', '#8c8072'], railway_yard: ['#f3eee0', '#b3a899'], light_rail: ['#f3eee0', '#8c8072'], subway: '#8a76b8', tram: '#a0917f', dam: '#a89d8d',
      country_border: '#8a5a78', region_border: '#ae8fa0', district_border: '#c9b6ba', contour: '#b98d5c',
    },
  },
  // Greys only: for paper, and so that the colours of the data are the only ones.
  mono: {
    theme: 'light',
    relief: {},
    picture: false,
    text: {
      country: '#3a3a3a', region: '#616161', district: '#616161', city: '#161616', town: '#303030', area: '#616161', water: '#525d66', green: '#5a635a',
      road: '#4c4c4c', house: '#616161', stay: '#5f5f5f', shop: '#5f5f5f', food: '#5f5f5f', care: '#5f5f5f', study: '#5f5f5f', money: '#5f5f5f',
      civic: '#5f5f5f', culture: '#5f5f5f', nature: '#5f5f5f', transit: '#5f5f5f',
    },
    colors: {
      halo: '#ffffff', land: '#f6f6f6', ocean: '#d3d6d9', ...all(WATER, '#c6cace'), river_area: '#d3d6d9', lake: '#d3d6d9', reservoir: '#d3d6d9', pool: '#c6cace',
      space: '#e3e4e6', sky: '#e6e7e9',
      forest: '#e6e8e6', grass: '#eeefee', scrub: '#ecedec', farmland: '#f2f2f1', wetland: '#e6e9e9', sand: '#f0f0ee', rock: '#e4e4e4', glacier: '#fafbfc',
      park: '#e1e4e1', nature_reserve: '#ebedeb', garden: '#e4e6e4', pitch: '#dcdfdc', cemetery: '#e4e5e4', military: '#e9e7e7',
      residential: '#eeeeee', industrial: '#e8e8e8', ...all(YARDS, '#ebebeb'), runway: '#cccccc', taxiway: '#d6d6d6', apron: '#e2e2e2', aerodrome: '#e9e9e9',
      building: ['#dedede', '#bcbcbc'], building_part: ['#dedede', '#bcbcbc'], building_wall: '#cdcdcd',
      motorway: ['#9a9a9a', '#6f6f6f'], motorway_link: ['#a6a6a6', '#7a7a7a'], trunk: ['#b0b0b0', '#808080'], trunk_link: ['#bababa', '#8a8a8a'],
      primary: ['#c8c8c8', '#939393'], primary_link: ['#cfcfcf', '#9a9a9a'], secondary: ['#dcdcdc', '#a3a3a3'], secondary_link: ['#e1e1e1', '#aaaaaa'],
      tertiary: ['#ffffff', '#b3b3b3'], tertiary_link: ['#ffffff', '#b8b8b8'], ...all(STREETS, ['#ffffff', '#c8c8c8']), pedestrian: ['#f4f4f4', '#c8c8c8'],
      ...all(PATHS, '#acacac'), road_construction: '#c9c9c9', ferry: '#9aa0a6',
      railway: ['#f6f6f6', '#8f8f8f'], railway_yard: ['#f6f6f6', '#b5b5b5'], light_rail: ['#f6f6f6', '#8f8f8f'], subway: '#8f8f8f', tram: '#a3a3a3', aerialway: '#8f8f8f', dam: '#b5b5b5',
      country_border: '#6b6b6b', region_border: '#a3a3a3', district_border: '#c2c2c2', contour: '#c4c4c4',
    },
  },
};

function paletteOf({ text, colors = {} }: Draft): Palette {
  const out: Partial<Record<PaletteName, Exclude<PaletteEntry, string>>> = {};
  for (const [name, c] of Object.entries(colors) as [PaletteName, string | readonly [string, string]][]) out[name] = typeof c === 'string' ? { color: c } : { color: c[0], outline: c[1] };
  for (const [group, names] of Object.entries(TEXT) as [keyof Inks, readonly PaletteName[]][]) for (const n of names) out[n] = { ...out[n], label: text[group] };
  return out;
}

const facts = ({ theme, relief, picture }: Draft): StyleFacts => Object.freeze({ theme, relief: Object.freeze({ ...relief }), picture });
export const STYLES = Object.freeze(Object.fromEntries(Object.entries(DRAFTS).map(([id, d]) => [id, facts(d)]))) as Readonly<Record<MapStyle, StyleFacts>>;

const made = new Map<MapStyle, StyleSheet>();
export function sheetOf(style: MapStyle): StyleSheet {
  if (!Object.hasOwn(DRAFTS, style)) throw new TypeError(`Unknown style: ${String(style)}`);
  const known = made.get(style);
  if (known) return known;
  const sheet = { ...STYLES[style], palette: flattenPalette(paletteOf(DRAFTS[style])) };
  made.set(style, sheet);
  return sheet;
}
