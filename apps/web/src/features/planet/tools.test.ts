import { describe, expect, it } from 'vitest';
import { planetDict } from '../../i18n/planet';
import { addPoint, crosses, ruler, setKind } from './ruler';
import { corners } from './strip';

describe('words of the bodies', () => {
  const keys = (o: object, at = ''): string[] => Object.entries(o).flatMap(([k, v]) => (v && typeof v === 'object' && !Array.isArray(v) ? keys(v, `${at}${k}.`) : [`${at}${k}`]));
  // The compiler does not compare the lists kept by an id: kinds, facts, groups.
  it('are there in all three languages', () => {
    const ru = keys(planetDict.ru).sort();
    expect(keys(planetDict.kk).sort()).toEqual(ru);
    expect(keys(planetDict.en).sort()).toEqual(ru);
  });
});

describe('the ruler', () => {
  it('sees crossed sides around a pole and over the far meridian', () => {
    expect(crosses([[0, 80], [90, 80], [180, 80], [-90, 80]])).toBe(false);
    expect(crosses([[0, 80], [180, 80], [90, 80], [-90, 80]])).toBe(true);
    expect(crosses([[175, 5], [-175, 5], [-175, -5], [175, -5]])).toBe(false);
    expect(crosses([[175, 5], [-175, -5], [-175, 5], [175, -5]])).toBe(true);
  });
  it('begins another crater with the third press, and keeps two points of a figure for it', () => {
    ruler.set({ kind: 'line', points: [[0, 0], [1, 0], [2, 0]] });
    setKind('crater');
    expect(ruler.get().points).toHaveLength(2);
    addPoint([5, 5]);
    expect(ruler.get().points).toEqual([[5, 5]]);
    addPoint([NaN, 0]);
    expect(ruler.get().points).toHaveLength(1);
  });
});

describe('the cut-out relief', () => {
  const strip = { along: 3, across: 3, long: 1000, wide: 300, heights: [0, 100, 0, 50, null, 20, 0, 400, 0] };
  it('fits its picture whichever way it is turned and leaves a gap where the height is unknown', () => {
    for (const turn of [-180, -90, -28, 0, 45, 90])
      for (const times of [1, 30]) {
        const p = corners(strip, { width: 350, height: 220, turn, times });
        expect(p[4]).toBeNull();
        for (const q of p) if (q) expect(q[0] >= 0 && q[0] <= 350 && q[1] >= 0 && q[1] <= 220).toBe(true);
      }
  });
});
