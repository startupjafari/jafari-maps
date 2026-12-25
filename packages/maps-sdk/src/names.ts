import { PALETTE_NAMES, type PaletteName } from './palette.js';

/** What a palette colours besides classes of the map. */
const NOT_CLASSES = ['sky', 'space', 'halo', 'building_wall', 'contour'] as const;
export type ClassName = Exclude<PaletteName, (typeof NOT_CLASSES)[number]>;

/** Every class of the map that is drawn: what `setClassOpacity` takes. */
export const CLASS_NAMES = Object.freeze(PALETTE_NAMES.filter((n) => !(NOT_CLASSES as readonly string[]).includes(n))) as readonly ClassName[];

/**
 * Signs for points of an overlay. A test in `crates/mapengine/src/icons.rs` compares them with the engine. Names of classes that have
 * a sign on the map (`cafe`, `museum`, `bus_stop`, …) are understood as well.
 */
export const OVERLAY_ICONS = Object.freeze([
  'school', 'cap', 'blocks', 'hospital', 'cross', 'pill', 'bank', 'columns', 'shield', 'flag', 'letter', 'case', 'building',
  'cart', 'bag', 'food', 'cup', 'glass', 'bed', 'star', 'eye', 'mask', 'film', 'obelisk', 'ball', 'tree', 'tent', 'mountain',
  'fuel', 'plug', 'bolt', 'parking', 'wrench', 'truck', 'bus', 'tram', 'metro', 'train', 'plane', 'ship', 'rocket', 'cone', 'camera',
  'water', 'wave', 'fire', 'quake', 'sun', 'cloud', 'rain', 'snow', 'wind', 'thermometer', 'sensor', 'info', 'warning', 'dot', 'cyclone', 'volcano',
] as const);
export type OverlayIcon = (typeof OVERLAY_ICONS)[number];

/** Checks names before anything reaches the map. */
export function checkClasses(names: readonly string[]): string[] {
  if (!Array.isArray(names)) throw new TypeError('A list of classes is expected');
  for (const n of names) if (!(CLASS_NAMES as readonly string[]).includes(n)) throw new TypeError(`Unknown class: ${n}`);
  return [...names];
}
