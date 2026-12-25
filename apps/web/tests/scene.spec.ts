/* The divider between two pictures, the show of places, slopes and higher mountains. Pictures are of tests/fake-layers.ts, the map is
 * that of the server; the last scenario needs a dataset with heights. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers, pictureLayer } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const sheet = (p: Page) => p.locator('#sheet');
const divider = (p: Page) => p.getByRole('slider', { name: 'Шторка между снимками' });
const ready = async (page: Page, hash: string) => {
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
};
async function pictures(page: Page, hash: string) {
  const fake = new FakeLayers();
  fake.layers.push(pictureLayer());
  await fake.install(page);
  await ready(page, hash);
}
const address = (page: Page) => page.evaluate(() => decodeURIComponent(location.hash));

test('two days are compared: the divider, the real dates and the link', async ({ page }) => {
  await pictures(page, '/#at=43.24,76.9,10&l=days&p=satellite');
  await sheet(page).getByRole('button', { name: 'Сравнить два снимка' }).click();
  await expect(divider(page)).toHaveAttribute('aria-valuenow', '50');
  await expect(divider(page)).toHaveAttribute('aria-valuetext', /Слева: .*20\d\d.*; справа: .*20\d\d/);
  expect(await address(page)).toMatch(/cmp=0\.5,days\/20\d\d-\d\d-\d\d,days\/20\d\d-\d\d-\d\d/);

  await divider(page).focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('PageUp');
  await expect(divider(page)).toHaveAttribute('aria-valuenow', '62');
  await expect.poll(() => address(page)).toContain('cmp=0.62,');
  const box = (await divider(page).boundingBox())!;
  await page.mouse.move(box.x + 30, box.y + 22);
  await page.mouse.down();
  await page.mouse.move(800, 200, { steps: 4 });
  await page.mouse.up();
  await expect.poll(() => address(page)).toMatch(/cmp=0\.7[23]\d*,/);

  const shared = await address(page);
  const said = await divider(page).getAttribute('aria-valuetext');
  await page.goto('about:blank');
  await ready(page, `/${shared}`);
  await expect(divider(page)).toHaveAttribute('aria-valuetext', said!);
  await sheet(page).getByRole('button', { name: 'Закончить сравнение' }).click();
  await expect(divider(page)).toBeHidden();
  await expect.poll(() => address(page)).not.toContain('cmp=');
});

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

test('slopes have a legend, and higher mountains say so', async ({ page, request }) => {
  const list = (await (await request.get('/api/v1/datasets')).json()) as { terrain?: unknown }[];
  test.skip(!list[0]?.terrain, 'no heights in the dataset');
  await ready(page, '/#at=43.1,77.05,10,0,50&p=view');
  await expect(sheet(page).getByText('Крутизна склонов')).toBeHidden();
  await sheet(page).getByRole('switch', { name: /Уклоны/ }).click();
  await expect(sheet(page).getByText('круче 45°')).toBeVisible();
  await expect(sheet(page).getByText('Включите «Объёмные горы»')).toBeVisible();
  await sheet(page).getByRole('switch', { name: /Объёмные горы/ }).click();
  const height = sheet(page).getByRole('slider', { name: /Высота гор/ });
  await height.focus();
  await page.keyboard.press('End');
  await expect(sheet(page).getByText('в 3 раза выше настоящих')).toBeVisible();
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('jm.settings')!).relief)).toMatchObject({ slopes: true, surface: true, exaggeration: 3 });
});

for (const theme of THEMES)
  test(`the new screens on three widths, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    await pictures(page, '/#at=43.24,76.9,10&l=days&p=satellite&cmp=0.5');
    for (const [width, height] of SIZES) {
      await page.setViewportSize({ width, height });
      await expect(divider(page)).toBeVisible();
      await look(page, 'compare');
    }
    await page.evaluate(() => (location.hash = '#at=43.24,76.9,10&p=tour'));
    await sheet(page).getByRole('button', { name: 'Добавить этот вид' }).click();
    await sheet(page).getByRole('button', { name: /Настроить сцену/ }).click();
    for (const [width, height] of SIZES) {
      await page.setViewportSize({ width, height });
      await look(page, 'tour');
    }
  });
