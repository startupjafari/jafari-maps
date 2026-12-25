import type { Theme } from './types.js';

export interface SlopeClass {
  /** Degrees; up to where the next class begins. Below the first one the ground keeps its colour. */
  from: number;
  color: string;
}

const FROM = [5, 15, 25, 35, 45] as const;
const table = (colors: readonly string[]): readonly SlopeClass[] => FROM.map((from, i) => ({ from, color: colors[i]! }));

/** Colours of `Relief.slopes`, for a legend. They lie on the map at 0.7 of their strength. The same numbers as in shaders/relief.wgsl. */
export const SLOPE_CLASSES: Readonly<Record<Theme, readonly SlopeClass[]>> = {
  dark: table(['#5c4a16', '#966218', '#d4702c', '#f48a70', '#ffccd6']),
  light: table(['#f7e08b', '#f0a83c', '#dc5f2e', '#a8263f', '#54104c']),
};
