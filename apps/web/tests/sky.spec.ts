/* The Earth as it is now: nothing to choose, the pictures the server may not have. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const AT = '#at=30,60,1.6';
const sheet = (p: Page) => p.locator('#sheet');
const ready = async (p: Page) => {
  await expect(p.locator('#map')).toBeAttached();
  await expect(p.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
};
const picture = (id: string, name: string, year: number) => ({
  id, group: 'nature', theme: 'satellite', names: { ru: name }, origin: 'source', geometry: 'raster', color: '#5c7cfa', icon: 'satellite', min_zoom: 0, count: 0, categories: [], legend: [],
  source: { id, name, license: 'LicenseRef-test', attribution: `NASA: ${name}`, url: 'https://example.org/licence' },
  time: { kind: 'reference', observed: `${year}-01-01T00:00:00Z`, fetched: '2026-12-22T09:00:00Z' }, status: 'current', version: '1', raster: { version: 1, min_zoom: 0, max_zoom: 5, bbox: [-180, -85, 180, 85] },
});
const withPictures = async (p: Page) => {
  const fake = new FakeLayers();
  fake.layers.push(picture('gibs-blue-marble', 'Голубой мрамор', 2004), picture('gibs-black-marble', 'Чёрный мрамор', 2016));
  await fake.install(p);
  return fake;
};

test('the pictures of the globe are there and named', async ({ page }) => {
  const fake = await withPictures(page);
  await page.goto(`/${AT}`);
  await ready(page);
  await expect.poll(() => fake.pictures).toBeGreaterThan(0);
  await expect(page.locator('.credit')).toContainText(/Голубой мрамор|Источники/);
});

test('without the pictures the map works, and old settings and links do no harm', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await new FakeLayers().install(page);
  await page.addInitScript(() => localStorage.setItem('jm.settings', JSON.stringify({ projection: 'mercator', atmosphere: { sun: 'off', stars: false } })));
  await page.goto(`/${AT}&p=view&t=2026-06-21T12:00Z`);
  await ready(page);
  await expect(sheet(page).getByText('Небо и Солнце')).toHaveCount(0);
  await expect(sheet(page).getByText('Форма мира')).toHaveCount(0);
  await expect(sheet(page).getByText('Угол обзора')).toHaveCount(0);
  expect(errors).toEqual([]);
});

for (const theme of THEMES)
  for (const [width, height] of SIZES)
    test(`looks right: ${theme} ${width}`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme: theme });
      await withPictures(page);
      await page.goto(`/${AT}&p=view`);
      await ready(page);
      await look(page, 'sky');
    });
