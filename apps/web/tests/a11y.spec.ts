import { expect, test } from '@playwright/test';
import { look, THEMES } from './look';

const AT = '#at=43.2389,76.9455,14';
const SCREENS: Record<string, string> = {
  map: AT,
  search: `${AT}&p=search`,
  results: `${AT}&p=search&q=${encodeURIComponent('аптека')}`,
  here: `${AT}&here=43.2389,76.9455`,
  route: `${AT}&p=route&via=43.2380,76.9450;43.2600,76.9280`,
  measure: `${AT}&p=measure`,
  layers: `${AT}&p=layers&l=education`,
  weather: `${AT}&p=weather`,
  satellite: `${AT}&p=satellite`,
  places: `${AT}&p=places`,
  view: `${AT}&p=view`,
  about: `${AT}&p=about`,
  admin: '#admin=users',
};

for (const theme of THEMES)
  for (const [w, h] of [[390, 844], [820, 1180], [1440, 900]] as const)
    test(`no axe violations: ${theme}, ${w} px`, async ({ browser }) => {
      test.setTimeout(240_000);
      const context = await browser.newContext({ colorScheme: theme, viewport: { width: w, height: h }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      for (const [name, hash] of Object.entries(SCREENS)) {
        // One page for all: a new map for every screen is what takes the time here.
        if (name === 'map') await page.goto(`/${hash}`);
        else await page.evaluate((h) => (location.hash = h), hash);
        if (name !== 'map') await expect(page.locator(name === 'admin' ? '.admin' : '#sheet')).toBeVisible();
        await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
        await expect(page.locator('.jm-skeleton')).toHaveCount(0);
        await look(page, name);
      }
      await context.close();
    });
