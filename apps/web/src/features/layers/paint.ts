import type { CatalogLayer, MapShape, Mark } from '../../lib/catalog';

/** Colour of an object: its own, of its category, of the layer. */
export function painter(l: Pick<CatalogLayer, 'categories' | 'color'>): (x: Pick<Mark | MapShape, 'color' | 'category'>) => string {
  const byKind = new Map(l.categories.map((c) => [c.id, c.color]));
  return (x) => x.color ?? (x.category && byKind.get(x.category)) ?? l.color;
}

const channel = (hex: string, i: number) => {
  const v = parseInt(hex.slice(i, i + 2), 16) / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
};
const light = (hex: string) => 0.2126 * channel(hex, 1) + 0.7152 * channel(hex, 3) + 0.0722 * channel(hex, 5);
/** Black or white, whichever is easier to read: one of the two always has a contrast of 4.58 or more. */
export const textOn = (color: string) => (light(color) + 0.05 >= Math.sqrt(1.05 * 0.05) ? '#000000' : '#ffffff');

/** The colour with an opacity of 0..1. */
export const paler = (hex: string, share: number) => {
  const alpha = Math.round(share * 255);
  return alpha < 255 ? `${hex}${alpha.toString(16).padStart(2, '0')}` : hex;
};
