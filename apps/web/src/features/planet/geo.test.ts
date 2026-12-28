import { describe, expect, it } from 'vitest';
import { between, circle, distance, parsePlace, phaseName, phaseOf, skyAt, solarTime, towards, zoomFor, metresPerPixel } from './geo';
import { craftAt, placeAt, since, until } from './ephemeris';

const R = 1_737_400;
const near = (p: readonly number[] | null, q: readonly number[], d = 4) => {
  expect(p).not.toBeNull();
  p!.forEach((v, i) => expect(v).toBeCloseTo(q[i]!, d));
};

describe('coordinates', () => {
  it.each([
    ['20.19 N 30.77 E', [30.77, 20.19]],
    ['20.19N, 30.77W', [-30.77, 20.19]],
    ['-43.3 -11.2', [-11.2, -43.3]],
    ['−43.3, −11.2', [-11.2, -43.3]],
    ['43,3 11,2', [11.2, 43.3]],
    ['-43 -11', [-11, -43]],
    ['0 0', [0, 0]],
    ['10 200', [-160, 10]],
    ["43°18' S 11°12' W", [-11.2, -43.3]],
    ['43° 18′ 00″ ю.ш. 11° 12′ 00″ з.д.', [-11.2, -43.3]],
    ['43.3 Ю 11.2 З', [-11.2, -43.3]],
    ['8.5 с. ш., 31.4 в. д.', [31.4, 8.5]],
    ['С 8.5 В 31.4', [31.4, 8.5]],
    ['N 8 30 E 31 24', [31.4, 8.5]],
    ['31.4 E 8.5 N', [31.4, 8.5]],
    ['43.3 О 11.2 Б', [-11.2, -43.3]],
    ['8.5 с.е. 31.4 ш.б.', [31.4, 8.5]],
    ["-43°18' -11°12'", [-11.2, -43.3]],
    ['89.9 S 0 E', [0, -89.9]],
  ] as const)('%s', (text, at) => near(parsePlace(text), at));
  it.each(['Tycho', 'Apollo 11', '20', '95 10', '20 400', '-20 S 10 E', '43.5 18 S 11 W', '43 75 S 11 W', '', '1 2 3', 'N E'])('is not a place: %s', (text) => expect(parsePlace(text)).toBeNull());
});

describe('the sphere', () => {
  it('measures along the great circle, over the pole as well', () => {
    expect(distance([0, 0], [90, 0], R)).toBeCloseTo((Math.PI / 2) * R, 3);
    expect(distance([0, 80], [180, 80], R)).toBeCloseTo((20 * Math.PI * R) / 180, 3);
    near(between([0, 80], [180, 80], 2)[1]!.slice(1), [90]);
    near(between([170, 0], [-170, 0], 2)[1]!, [180, 0]);
  });
  it('goes there and comes back', () => {
    const p = towards([-11.2, -43.3], 60, 200_000, R);
    expect(distance([-11.2, -43.3], p, R)).toBeCloseTo(200_000, 2);
    for (const q of circle([0, 89.5], 50_000, R)) expect(distance([0, 89.5], q, R)).toBeCloseTo(50_000, 2);
  });
  it('fits a size into the window', () => {
    const z = zoomFor(86_000, 300, -43, R);
    expect(metresPerPixel(-43, z, R) * 300).toBeCloseTo(86_000, 3);
  });
});

describe('the sky', () => {
  it('has the Sun overhead at noon and on the horizon a quarter of a turn away', () => {
    expect(solarTime(30, [30, 1])).toBe(12);
    expect(solarTime(-60, [30, 1])).toBe(6);
    expect(solarTime(-150, [30, 1])).toBe(0);
    expect(skyAt([30, 1], [30, 1]).elevation).toBeCloseTo(90);
    expect(skyAt([120, 0], [30, 0]).elevation).toBeCloseTo(0);
    // The Earth is near: at the edge of the visible side it is a little lower.
    expect(skyAt([90, 0], [0, 0], 384_400_000 / R).elevation).toBeCloseTo(-0.259, 2);
    expect(skyAt([0, -60], [0, 0]).azimuth).toBeCloseTo(0);
  });
  it('names the phase as it is seen from the Earth', () => {
    expect(phaseName(phaseOf([0, 0], [0, 0]))).toBe('full');
    expect(phaseName(phaseOf([180, 0], [0, 0]))).toBe('new');
    // After the new Moon the eastern half is lit first.
    expect(phaseName(phaseOf([90, 0], [0, 0]))).toBe('firstQuarter');
    expect(phaseName(phaseOf([-90, 0], [0, 0]))).toBe('lastQuarter');
    expect(phaseName(phaseOf([130, 0], [0, 0]))).toBe('waxingCrescent');
    expect(phaseName(phaseOf([-40, 0], [0, 0]))).toBe('waningGibbous');
  });
  it('reads a table between its rows and never beyond them', () => {
    const t = { start: 1000, step: 100, lon: [177, 179, -179, -177, -175], lat: [0, 1, 4, 9, 16], km: [10, 20, 30, 40, 50] };
    near(placeAt(t, 1150)!.position.map(Math.abs), [180, 2.25]);
    expect(placeAt(t, 1250)!.km).toBeCloseTo(35);
    near(placeAt(t, until(t))!.position, [-177, 9]);
    near(placeAt(t, since(t))!.position, [179, 1]);
    expect(placeAt(t, 1099)).toBeNull();
    expect(placeAt(t, 1301)).toBeNull();
    expect(placeAt({ ...t, lon: [], lat: [] }, 1100)).toBeNull();
  });
  it('finds a spacecraft over the ground from where it is in space', () => {
    const km = 1837.4;
    const t = { start: 0, step: 10, xyz: [[km, km, 0, 0, 0], [0, 0, km, km, 0], [0, 0, 0, 0, km]] };
    const p = craftAt(t, 20, 1_737_400)!;
    near(p.position, [90, 0]);
    expect(p.km).toBeCloseTo(100);
    expect(craftAt(t, 31, 1_737_400)).toBeNull();
  });
});
