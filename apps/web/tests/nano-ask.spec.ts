/* When it is not clear what is meant, Jafari Nano asks once, and a press shows it at once. */
import { expect, type Page, test } from '@playwright/test';

const nano = (p: Page) => p.locator('.nano');
const line = (p: Page) => p.locator('#nano-input');
const card = (p: Page) => p.locator('.nano__answer');
const choice = (p: Page, name: RegExp) => card(p).locator('.answer__rows').getByRole('button', { name });

async function open(page: Page) {
  const asked: string[] = [];
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/plan$/, (r) => {
    asked.push(r.request().postDataJSON().text);
    return r.fulfill({ json: { plan: null, ms: 900 } });
  });
  await page.goto('/#at=51.13,71.43,9');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(line(page)).toBeFocused();
  return asked;
}
const ask = async (page: Page, text: string) => {
  await line(page).fill(text);
  await line(page).press('Enter');
};
const words = (page: Page, name: string) => expect(nano(page).getByRole('heading', { name, exact: true })).toBeVisible({ timeout: 40_000 });
const stop = async (page: Page) => {
  await expect(nano(page).locator('.nano__words[data-there]')).toBeVisible({ timeout: 40_000 });
  await page.keyboard.press('Escape');
  await expect(nano(page)).toHaveAttribute('data-phase', 'done');
};

test('one name of two places is asked about, and the press shows the one that is meant', async ({ page }) => {
  const asked = await open(page);
  await ask(page, 'покажи Балхаш');
  await expect(card(page).getByRole('heading')).toHaveText('Что вы имели в виду?');
  await expect(card(page).locator('.answer__rows li')).toHaveCount(2);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/ask-${test.info().project.name}.png` });
  await choice(page, /озеро/).click();
  await words(page, 'Балхаш');
  await expect(nano(page)).toContainText('Озеро');
  await stop(page);
  // Another word in the request tells it already.
  await ask(page, 'покажи город Балхаш');
  await words(page, 'Балхаш');
  await expect(card(page)).toHaveCount(0);
  await stop(page);
  expect(asked).toEqual([]);
});

test('two places without a word of what to do', async ({ page }) => {
  await open(page);
  await ask(page, 'Рим Афины');
  await expect(card(page).locator('.answer__rows li')).toHaveCount(3);
  await choice(page, /Сравнить/).click();
  await expect(nano(page).locator('.nano__versus')).toBeVisible({ timeout: 110_000 });
});

test('what is clear is not asked about', async ({ page }) => {
  await open(page);
  await ask(page, 'лети в Павлодар');
  await words(page, 'Павлодар');
  await expect(page.getByText('Что вы имели в виду?')).toHaveCount(0);
});

test('the second of two requests waits for its turn', async ({ page }) => {
  await open(page);
  await ask(page, 'лети в Осло и расскажи про погоду в Бергене');
  await words(page, 'Осло');
  await stop(page);
  await nano(page).getByRole('button', { name: /^Дальше: расскажи про погоду в Бергене/ }).click();
  await expect(card(page).getByRole('heading')).toContainText('Берген', { timeout: 40_000 });
  await expect(nano(page).getByRole('button', { name: /^Дальше/ })).toHaveCount(0);
});
