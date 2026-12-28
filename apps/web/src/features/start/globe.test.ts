import { expect, it } from 'vitest';
import { landDots, project } from './globe';

const RAD = Math.PI / 180;
const dots = landDots();
const near = (lat: number, lon: number) => dots.some((d) => Math.abs(Math.asin(d.sin) / RAD - lat) < 1 && Math.abs(d.lon / RAD - lon) * d.cos < 1);

it('has the land where it is and water where there is none', () => {
  for (const [name, lat, lon] of [['Kazakhstan', 48, 67], ['Brazil', -10, -52], ['Sahara', 23, 10], ['Australia', -25, 134], ['Antarctica', -82, 60], ['Greenland', 73, -40]] as const) expect(near(lat, lon), name).toBe(true);
  for (const [name, lat, lon] of [['Atlantic', 30, -40], ['Pacific', 0, -140], ['Indian Ocean', -30, 80], ['Caspian Sea', 41.5, 50.8], ['Arctic', 88, 0]] as const) expect(near(lat, lon), name).toBe(false);
});

it('shows north above, east to the right, and hides the far side', () => {
  const at = (lat: number, lon: number) => project({ lon: lon * RAD, sin: Math.sin(lat * RAD), cos: Math.cos(lat * RAD) }, 67 * RAD, 24 * RAD);
  const [x, y, z] = at(24, 67);
  expect([x, y, z].map((v) => Math.round(v * 1e6) / 1e6 + 0)).toEqual([0, 0, 1]);
  expect(at(24, 90)[0]).toBeGreaterThan(0);
  expect(at(60, 67)[1]).toBeLessThan(0);
  expect(at(-24, 67 - 180)[2]).toBeCloseTo(-1);
});
