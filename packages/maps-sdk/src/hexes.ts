import { amount, edge, numbers, paint, rank } from './checks.js';
import type { Engine } from './engine.js';
import type { HexOverlay } from './types.js';

export interface FlatHexes {
  type: 'hexes';
  /** With a space between them. */
  cells: string;
  colors: Uint8Array;
  heights: Float32Array;
  outlineColor: Float32Array;
  outline: number;
  order: number;
}

const MOST = 20_000;
/** Base cells that are pentagons. */
const PENTAGONS = new Set([4, 14, 24, 38, 49, 58, 63, 72, 83, 97, 107, 117]);

/** Whether a text is the index of a cell of H3, hexadecimal. The engine takes no other. */
export function isCell(text: string): boolean {
  // Bits of an index: 0, mode 1 (4 bits), 0 (3), resolution (4), base cell (7), 15 digits of 3 bits.
  const m = /^0?8([0-9a-f])([0-9a-f]{13})$/i.exec(text);
  if (!m) return false;
  const resolution = parseInt(m[1]!, 16);
  // 52 bits: a number holds them exactly.
  const v = parseInt(m[2]!, 16);
  const base = Math.floor(v / 2 ** 45);
  if (base > 121) return false;
  let first = 0;
  for (let r = 1; r <= 15; r++) {
    const digit = Math.floor(v / 2 ** (3 * (15 - r))) % 8;
    if ((digit === 7) !== r > resolution) return false;
    if (first === 0 && r <= resolution) first = digit;
  }
  return !(first === 1 && PENTAGONS.has(base));
}

/** One text goes into wasm faster than thousands. */
export function joined(cells: readonly string[]): string {
  for (const c of cells) if (typeof c !== 'string' || !isCell(c)) throw new TypeError(`Not a cell of H3: ${String(c)}`);
  return cells.join(' ');
}

export function checkHexes(o: HexOverlay): FlatHexes {
  const n = amount('Cells', o.cells.length, MOST);
  if (!o.colors) throw new TypeError('Cells need colors');
  return {
    type: 'hexes',
    cells: joined(o.cells),
    colors: paint('colors', o.colors, n, o.color, o.opacity),
    // Higher than any mountain on Earth a hundred times over is a mistake.
    heights: o.heights ? numbers('heights', o.heights, n, 0, 0, 1e6) : new Float32Array(),
    ...edge(o),
    order: rank(o.order),
  };
}

export function pushHexes(e: Engine, id: string, o: FlatHexes): void {
  e.set_hexes(id, o.cells, o.colors, o.heights, o.outlineColor, o.outline, o.order);
}
