import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

const AT = '#at=43.2389,76.9455,14';
const SCREENS: Record<string, string> = {
  map: AT,
  search: `${AT}&p=search`,
  results: `${AT}&p=search&q=${encodeURIComponent('аптека')}`,
  here: `${AT}&here=43.2389,76.9455`,
  route: `${AT}&p=route&via=43.2380,76.9450;43.2600,76.9280`,
  measure: `${AT}&p=measure`,
  places: `${AT}&p=places`,
  view: `${AT}&p=view`,
  about: `${AT}&p=about`,
  admin: '#admin=users',
};

for (const theme of ['dark', 'light'] as const)
  for (const [w, h] of [[390, 844], [820, 1180], [1440, 900]] as const)
    test(`no axe violations: ${theme}, ${w} px`, async ({ browser }) => {
      test.setTimeout(240_000);
      const context = await browser.newContext({ colorScheme: theme, viewport: { width: w, height: h }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      for (const [name, hash] of Object.entries(SCREENS)) {
        // One page for all: a new map for every screen is what takes the time here.
        if (name === 'map') await page.goto(`/${hash}`);
        else await page.evaluate((h) => (location.hash = h), hash);
        if (name !== 'map') await expect(page.locator(name === 'admin' ? '.admin h1' : '#sheet')).toBeVisible();
        await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
        await expect(page.locator('.jm-skeleton')).toHaveCount(0);
        const { violations } = await new AxeBuilder({ page })
          // Results on the map may overlap; each has an equal target in the list (WCAG 2.5.8, "Equivalent").
          .exclude('.pin--dot')
          .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze();
        expect(violations.map((v) => `${name}: ${v.id} ${v.nodes.map((n) => n.target.join(' ')).slice(0, 4)}`)).toEqual([]);
        // 44 px targets. The grip is a thin strip, but the whole sheet header drags.
        const small = await page.evaluate(() =>
          [...document.querySelectorAll<HTMLElement>('button, input:not([type=file]), [role=option]')]
            .filter((e) => e.checkVisibility() && !e.closest('[inert]'))
            .map((e) => [e, e.getBoundingClientRect()] as const)
            .filter(([e, r]) => (r.width < 43.5 || r.height < 43.5) && !e.matches('.sheet__grip, .pin--dot'))
            .map(([e, r]) => `${e.className} ${e.getAttribute('aria-label') ?? e.textContent} ${Math.round(r.width)}×${Math.round(r.height)}`),
        );
        expect(small, name).toEqual([]);
      }
      await context.close();
    });
