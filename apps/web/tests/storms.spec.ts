/* Hurricanes: a word when there are none, one mark with its way and its forecast when there is one, and its card. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers, stormLayer } from './fake-layers';
import { look, THEMES } from './look';

const sheet = (p: Page) => p.locator('#sheet');
async function open(page: Page, count: number, more = '') {
  const fake = new FakeLayers();
  fake.layers.push(stormLayer(count));
  await fake.install(page);
  await page.goto(`/#at=43.2389,76.9455,14${more}`);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}

test('no hurricanes is said in words', async ({ page }) => {
  await open(page, 0);
  await page.locator('#mode-layers').click();
  await expect(sheet(page).getByRole('switch', { name: 'Ураганы и тайфуны' })).toHaveAccessibleDescription(/Сейчас ураганов нет/);
});

for (const theme of THEMES)
  for (const [width, height] of [[390, 844], [1440, 900]] as const)
    test(`a storm opens its card, ${theme} ${width}`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme: theme });
      await open(page, 1, '&l=storms');
      const box = (await page.locator('#map').boundingBox())!;
      await expect(async () => {
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
        await expect(sheet(page)).toContainText('Nolo', { timeout: 1500 });
      }).toPass({ timeout: 45_000 });
      for (const text of ['Ураган (тайфун), категория 3', 'Прогноз: ветер через 24 ч', 'National Hurricane Center']) await expect(sheet(page)).toContainText(text);
      await look(page, `storm ${theme} ${width}`);
    });
