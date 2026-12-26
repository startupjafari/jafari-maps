/* Jafari Nano about itself: places by name, layers by words, several orders, why, undo, and the map without a connection. */
import { expect, type Page, test } from '@playwright/test';

const nano = (p: Page) => p.locator('.nano');
const line = (p: Page) => p.locator('#nano-input');
const title = (p: Page, name: string | RegExp) => nano(p).getByRole('heading', { name, exact: true });
const look = async (page: Page, name: string) => {
  if (!process.env.LOOK) return;
  await page.waitForTimeout(600);
  await page.screenshot({ path: `${process.env.LOOK}/${name}.png` });
};
async function open(page: Page, at = '43.238,76.945,13') {
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: false } }));
  await page.goto(`/#at=${at}`);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(line(page)).toBeVisible();
}
const ask = async (page: Page, text: string) => {
  await line(page).fill(text);
  await line(page).press('Enter');
};

test('a place is remembered by name, understood later and forgotten', async ({ page }) => {
  await open(page);
  await ask(page, 'запомни это место как Дом');
  await expect(title(page, 'Запомнил: Дом')).toBeVisible({ timeout: 20_000 });
  await look(page, 'keep');
  await ask(page, 'что ты помнишь');
  await expect(title(page, 'Места, которые я помню')).toBeVisible();
  await ask(page, 'маршрут домой');
  await expect(title(page, 'Откуда ехать до места «Дом»?')).toBeVisible();
  await look(page, 'way');
  await ask(page, 'забудь дом');
  await expect(title(page, 'Забыл: Дом')).toBeVisible();
  await ask(page, 'отмени');
  await ask(page, 'что ты помнишь');
  await expect(nano(page).getByRole('button', { name: /^Дом/ })).toBeVisible();
});

test('layers, the look and the language by words, and back', async ({ page }) => {
  await open(page);
  await ask(page, 'включи аэропорты');
  await expect(title(page, /^Включено: Аэропорты/)).toBeVisible({ timeout: 20_000 });
  await look(page, 'layer');
  await ask(page, 'почему такой ответ');
  await expect(title(page, 'Откуда этот ответ')).toBeVisible();
  await expect(nano(page).getByText(/OurAirports/).first()).toBeVisible();
  await look(page, 'why');
  await nano(page).getByRole('button', { name: 'Назад к ответу' }).click();
  await expect(title(page, /^Включено: Аэропорты/)).toBeVisible();
  await nano(page).locator('.foot').getByRole('button', { name: 'Отменить' }).click();
  await expect.poll(() => page.url()).not.toContain('airports');
  await ask(page, 'светлая тема');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await look(page, 'light');
  await ask(page, 'на казахском');
  await expect(title(page, 'Тіл: қазақша')).toBeVisible();
  await look(page, 'kk');
  await ask(page, 'на русском');
  await expect(title(page, 'Язык: русский')).toBeVisible();
  await ask(page, 'включи драконов');
  await expect(title(page, 'Нет слоя «драконов»')).toBeVisible();
});

test('several orders of one request go one after another', async ({ page }) => {
  await open(page);
  await ask(page, 'включи аэропорты, покажи Астану и открой мои места');
  const steps = nano(page).getByRole('group', { name: 'Ход просьбы' });
  await expect(steps.getByRole('listitem')).toHaveCount(3);
  await look(page, 'steps');
  await expect(steps.locator('[aria-current]')).toContainText('Астану', { timeout: 20_000 });
  // Stopping the flight stops the orders too.
  await nano(page).getByRole('button', { name: 'Остановить' }).last().click({ timeout: 60_000 });
  await look(page, 'steps-held');
  await nano(page).getByRole('button', { name: 'Продолжить' }).click();
  await expect(steps.locator('[aria-current]')).toContainText('места');
});

test('an area is kept and opens without the server', async ({ page, context }) => {
  test.setTimeout(240_000);
  await open(page, '43.7384,7.4246,14');
  await ask(page, 'карта без интернета');
  await expect(title(page, 'Карта без связи')).toBeVisible();
  await nano(page).getByRole('button', { name: /^10.×.10/ }).click();
  await expect(nano(page).getByText(/Займёт около/)).toBeVisible({ timeout: 60_000 });
  await look(page, 'offline');
  await nano(page).getByRole('button', { name: 'Скачать' }).click();
  await expect(nano(page).getByRole('button', { name: /^Удалить область/ })).toBeVisible({ timeout: 120_000 });
  await look(page, 'offline-have');
  await context.setOffline(true);
  const failed: string[] = [];
  page.on('requestfailed', (r) => failed.push(r.url()));
  await page.reload();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await expect(page.locator('#mode-nano')).toBeVisible();
  await page.waitForTimeout(4000);
  await look(page, 'offline-open');
  await page.locator('#mode-nano').click();
  await ask(page, 'расстояние от Алматы до Астаны');
  await expect(nano(page).locator('h2, h3').filter({ hasText: /км/ }).first()).toBeVisible({ timeout: 20_000 });
  await look(page, 'offline-ask');
  await context.setOffline(false);
  await page.reload();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await ask(page, 'карта без интернета');
  await nano(page).getByRole('button', { name: /^Удалить область/ }).click();
  await expect.poll(() => page.evaluate(async () => [(await caches.keys()).length, (await navigator.serviceWorker.getRegistrations()).length])).toEqual([0, 0]);
});
