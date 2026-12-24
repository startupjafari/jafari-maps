/* The forecast of a model: which time the pictures are for, that it is a forecast, and the numbers of a place. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers, modelLayer } from './fake-layers';

const sheet = (p: Page) => p.locator('#sheet');
const bar = (p: Page) => p.getByRole('region', { name: 'Прогноз погоды на карте' });

async function open(page: Page, o = {}) {
  const fake = new FakeLayers();
  fake.layers.push(modelLayer('temperature', 'Прогноз: температура', false, o), modelLayer('rain', 'Прогноз: осадки', true, o));
  await fake.install(page);
  // Steppe, without places to click on.
  await page.goto('/#at=46.9,68.4,6&l=model_temperature,model_rain');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return fake;
}

test('the map says for what time the forecast is and when it was made', async ({ page }) => {
  const fake = await open(page);
  await expect(bar(page)).toContainText('Прогноз на');
  await expect(bar(page)).toContainText('выпуск модели');
  await expect(bar(page)).toContainText('осадки с');
  await expect.poll(() => new Set(fake.times.map((p) => p.get('layer')))).toEqual(new Set(['temperature', 'rain']));
  const first = fake.times[0]!.get('time')!;
  expect(Date.parse(first)).toBeGreaterThanOrEqual(Date.now() - 60_000);

  await bar(page).getByRole('button', { name: 'Позже' }).click();
  await expect.poll(() => Date.parse(fake.times.at(-1)!.get('time')!) - Date.parse(first)).toBe(21_600_000);
  await expect(bar(page)).not.toContainText('срок уже прошёл');
  const slider = bar(page).getByRole('slider', { name: /Прогноз на/ });
  await slider.focus();
  await page.keyboard.press('Home');
  await expect(bar(page)).toContainText('срок уже прошёл');
  await expect(bar(page).getByRole('button', { name: 'Раньше' })).toBeDisabled();
});

test('a click on the map tells the numbers of the place', async ({ page }) => {
  const fake = await open(page);
  await page.locator('#map').click({ position: { x: 700, y: 420 } });
  await expect(sheet(page).getByRole('heading', { name: 'Прогноз погоды здесь' })).toBeVisible();
  expect(Number(fake.places[0]!.get('lon'))).toBeGreaterThan(60);
  const rows = sheet(page).getByRole('row');
  await expect(rows.nth(0)).toContainText('Ветер, м/с');
  await expect(rows.nth(1)).toContainText('юго-западный');
  await expect(rows.nth(1)).toContainText('\u2212');
  await expect(sheet(page)).toContainText('Это расчёт, а не наблюдение');
  // The time of the map is not under the sheet.
  const [a, b] = [(await bar(page).boundingBox())!, (await sheet(page).boundingBox())!];
  expect(a.x + a.width <= b.x || b.x + b.width <= a.x).toBe(true);
  await sheet(page).getByRole('button', { name: 'Показать ещё' }).click();
  await expect(rows).toHaveCount(13);
  await expect(rows.nth(1)).toContainText('срок уже прошёл');
  // No wind at that time: nothing, not a zero.
  await expect(rows.nth(1).getByRole('cell').last()).toHaveText('—');
});

test('on a phone the time is under the buttons, not behind them', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 780 });
  await open(page);
  const [a, b] = [(await bar(page).boundingBox())!, (await page.locator('.quick').boundingBox())!];
  expect(a.y).toBeGreaterThanOrEqual(b.y + b.height);
  expect(a.x >= 0 && a.x + a.width <= 390).toBe(true);
});

test('an old forecast says so', async ({ page }) => {
  await open(page, { status: 'stale' });
  await expect(bar(page)).toContainText('Источник давно не присылал новых данных');
});
