/* The show of places, slopes and higher mountains. The map is that of the server; the last scenario needs a dataset with heights. */
import { expect, type Page, test } from '@playwright/test';
import { look, SIZES, THEMES } from './look';

const sheet = (p: Page) => p.locator('#sheet');
const ready = async (page: Page, hash: string) => {
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
};
const address = (page: Page) => page.evaluate(() => decodeURIComponent(location.hash));

test('a show of own scenes: add, name, order, play, pause and stop', async ({ page }) => {
  await ready(page, '/#at=43.24,76.9,8&p=tour');
  const add = sheet(page).getByRole('button', { name: 'Добавить этот вид' });
  await add.click();
  await page.evaluate(() => (location.hash = '#at=43.3,77,8.5&p=tour'));
  await expect.poll(() => address(page)).toContain('43.3,77');
  await page.waitForTimeout(800);
  await add.click();
  await sheet(page).getByRole('button', { name: /Настроить сцену 2/ }).click();
  await sheet(page).getByRole('textbox', { name: 'Название' }).fill('Горы');
  await sheet(page).getByRole('button', { name: 'Раньше' }).click();
  await expect(sheet(page).locator('.scenes__number + .row__text > .row__title')).toHaveText(['Горы', 'Сцена 1']);
  // Kept for the next visit.
  await page.reload();
  await expect(sheet(page).locator('.scenes__number + .row__text > .row__title')).toHaveText(['Горы', 'Сцена 1'], { timeout: 90_000 });
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });

  await sheet(page).getByRole('button', { name: 'Показать', exact: true }).click();
  const show = page.getByRole('region', { name: 'Идёт показ' });
  await expect(show).toContainText('Горы');
  await expect(sheet(page)).toBeHidden();
  await expect(page.locator('.credit__text')).toBeVisible();
  await show.getByRole('button', { name: 'Пауза' }).click();
  await expect(show.getByRole('button', { name: 'Продолжить' })).toBeVisible();
  await look(page, 'show');
  await page.keyboard.press('Escape');
  await expect(show).toBeHidden();
  // Escape ended the show, not the sheet.
  await expect(sheet(page)).toBeVisible();
  await expect(sheet(page).getByRole('button', { name: 'Показать', exact: true })).toBeFocused();
});

test('a hand on the map ends a show', async ({ page }) => {
  await ready(page, '/#at=43.24,76.9,8&p=tour');
  await sheet(page).getByRole('button', { name: /Показать: Вокруг этого места/ }).click();
  const show = page.getByRole('region', { name: 'Идёт показ' });
  await expect(show).toBeVisible();
  await page.mouse.move(700, 300);
  await page.mouse.down();
  await page.mouse.move(720, 320, { steps: 3 });
  await page.mouse.up();
  await expect(show).toBeHidden();
  await expect(page.getByText('Показ остановлен: карта ваша.')).toBeVisible();
});

test('the show opens from the map, and the view has nothing but the theme', async ({ page }) => {
  await ready(page, '/#at=43.1,77.05,10,0,50&p=view');
  await expect(sheet(page).getByRole('heading', { level: 3 })).toHaveText(['Тема']);
  await expect(sheet(page).getByRole('switch')).toHaveCount(0);
  const button = page.locator('.controls').getByRole('button', { name: 'Показ карты' });
  await button.click();
  await expect(page).toHaveURL(/p=tour/);
  await button.click();
  await expect(page).not.toHaveURL(/p=tour/);
});

for (const theme of THEMES)
  test(`the new screens on three widths, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    await ready(page, '/#at=43.24,76.9,10&p=tour');
    await sheet(page).getByRole('button', { name: 'Добавить этот вид' }).click();
    await sheet(page).getByRole('button', { name: /Настроить сцену/ }).click();
    for (const [width, height] of SIZES) {
      await page.setViewportSize({ width, height });
      await look(page, 'tour');
    }
  });
