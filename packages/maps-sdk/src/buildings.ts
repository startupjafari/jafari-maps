import type { Engine } from './engine.js';
import type { BuildingColors } from './types.js';
import { parseColor } from './color.js';

/** What the engine takes: decimetres and `0xRRGGBB`. */
export interface FlatColors {
  from: Uint32Array;
  colors: Uint32Array;
  unknown: number;
}

const NONE: FlatColors = { from: new Uint32Array(), colors: new Uint32Array(), unknown: 0 };

function solid(text: string): number {
  const [r, g, b, a] = parseColor(text) as unknown as [number, number, number, number];
  if (a !== 1) throw new TypeError(`Not an opaque colour: ${text}`);
  return (Math.round(r * 255) << 16) | (Math.round(g * 255) << 8) | Math.round(b * 255);
}

export function flattenColors(c: BuildingColors | null): FlatColors | null {
  if (!c) return null;
  const from = c.steps.map((s) => Math.round(s.from * 10));
  if (!from.length || from.length > 16) throw new TypeError('Steps of height: 1 to 16');
  if (!from.every((v, i) => v >= 0 && v <= 30_000 && (!i || v > from[i - 1]!))) throw new TypeError('Steps of height are metres from 0 to 3000, each higher than the last');
  return { from: Uint32Array.from(from), colors: Uint32Array.from(c.steps, (s) => solid(s.color)), unknown: solid(c.unknown) };
}

export function checkSelected(ids: readonly string[]): string[] {
  if (!Array.isArray(ids) || ids.length > 1000) throw new TypeError('A list of up to 1000 ids is needed');
  // The engine keeps two bits of 64 for the letter.
  const good = (id: unknown) => typeof id === 'string' && /^[nwro]\d{1,19}$/.test(id) && BigInt(id.slice(1)) < 1n << 62n;
  for (const id of ids) if (!good(id)) throw new TypeError(`Not the id of an object: ${String(id)}`);
  return [...new Set(ids)];
}

export interface Buildings {
  selected: string[];
  colors: FlatColors | null;
}

/** All of it, for a new engine as well. */
export function pushBuildings(e: Engine, b: Buildings): void {
  const { from, colors, unknown } = b.colors ?? NONE;
  e.set_height_colors(from, colors, unknown);
  e.set_selected(b.selected);
}
