/* The forecast of a model and the pictures by days: which time the map shows, that it is not an observation of now, and the
 * numbers of a place. The answers are of tests/fake-layers.ts. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers, modelLayer, pictureLayer } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const sheet = (p: Page) => p.locator('#sheet');
const bar = (p: Page) => p.getByRole('region', { name: 'Прогноз погоды на карте' });
const MODEL = '/#at=46.9,68.4,6&l=model_temperature,model_rain';

async function open(page: Page, hash = MODEL, o = {}) {
  const fake = new FakeLayers();
  fake.layers.push(modelLayer('temperature', 'Прогноз: температура', false, o), modelLayer('rain', 'Прогноз: осадки', true, o), modelLayer('clouds', 'Прогноз: облачность', false, o), modelLayer('clouds-low', 'Прогноз: облака нижнего яруса', false, o), pictureLayer());
  await fake.install(page);
  // Steppe, without places to click on.
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return fake;
}

test('the map says for what time the forecast is and when it was made', async ({ page }) => {
  const fake = await open(page);
  await expect(bar(page)).toContainText('Прогноз на');
  await expect(bar(page)).toContainText('Выпуск модели');
  await expect(bar(page)).toContainText('Сумма осадков с');
  await expect.poll(() => new Set(fake.times.map((p) => p.get('layer')))).toEqual(new Set(['temperature', 'rain']));
  const first = fake.times[0]!.get('time')!;
  expect(Date.parse(first)).toBeGreaterThanOrEqual(Date.now() - 60_000);

  await bar(page).getByRole('button', { name: 'Позже' }).click();
  await expect.poll(() => Date.parse(fake.times.at(-1)!.get('time')!) - Date.parse(first)).toBe(21_600_000);
  await expect(bar(page)).not.toContainText('Срок уже прошёл');
  const slider = bar(page).getByRole('slider', { name: /Прогноз на/ });
  await slider.focus();
  await page.keyboard.press('Home');
  await expect(bar(page)).toContainText('Срок уже прошёл');
  await expect(bar(page).getByRole('button', { name: 'Раньше' })).toBeDisabled();
});

test('the times are played one after another to the last one', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, '/#at=46.9,68.4,6&l=model_temperature');
  const slider = bar(page).getByRole('slider', { name: /Прогноз на/ });
  await slider.focus();
  await page.keyboard.press('End');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');
  await expect(slider).toHaveValue('9');
  await bar(page).getByRole('button', { name: 'Проиграть по срокам' }).click();
  await expect(bar(page).getByRole('button', { name: 'Остановить' })).toBeVisible();
  await expect(slider).toHaveValue('11', { timeout: 60_000 });
  await expect(bar(page).getByRole('button', { name: 'Проиграть по срокам' })).toBeVisible();
  // From the last one it begins anew, and a touch of the slider stops it.
  await bar(page).getByRole('button', { name: 'Проиграть по срокам' }).click();
  await expect(slider).toHaveValue('0');
  await slider.focus();
  await page.keyboard.press('ArrowRight');
  await expect(bar(page).getByRole('button', { name: 'Проиграть по срокам' })).toBeVisible();
});

test('one quantity is chosen of those the server has', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,6&p=layers');
  await sheet(page).getByRole('button', { name: /^Погода/ }).click();
  const what = sheet(page).getByRole('radiogroup', { name: 'Что показать на карте' });
  await expect(what.getByRole('radio')).toHaveText([/Температура/, /Осадки/, /Облачность/]);
  await what.getByRole('radio', { name: 'Облачность' }).click();
  await expect(page).toHaveURL(/l=model_clouds&/);
  await sheet(page).getByRole('radio', { name: 'Нижний' }).click();
  await expect(page).toHaveURL(/l=model_clouds-low&/);
  await expect(what.getByRole('radio', { name: 'Облачность' })).toBeChecked();
  await what.getByRole('radio', { name: 'Облачность' }).press('ArrowRight');
  await expect(what.getByRole('radio', { name: 'Температура' })).toBeChecked();
  await sheet(page).getByRole('button', { name: 'Убрать прогноз с карты' }).click();
  await expect(page).not.toHaveURL(/model_/);
});

test('a click on the map tells the numbers of the place', async ({ page }) => {
  const fake = await open(page);
  await page.locator('#map').click({ position: { x: 700, y: 520 } });
  await expect(sheet(page).getByRole('heading', { name: 'Прогноз погоды здесь' })).toBeVisible();
  await expect.poll(() => Number(fake.places[0]?.get('lon'))).toBeGreaterThan(60);
  const table = sheet(page).getByRole('table', { name: 'Прогноз погоды здесь' });
  await expect(table.getByRole('row', { name: /^Температура/ })).toContainText('\u2212');
  await expect(table.getByRole('row', { name: /^Ветер, м\/с/ })).toContainText('юго-западный');
  await expect(table.getByRole('row', { name: /^Влажность, %/ })).toContainText('расчёт');
  await expect(sheet(page)).toContainText('Это расчёт модели, а не наблюдение');
  // The time of the map is not under the sheet.
  const [a, b] = [(await bar(page).boundingBox())!, (await sheet(page).boundingBox())!];
  expect(a.x + a.width <= b.x || b.x + b.width <= a.x).toBe(true);
  const earlier = sheet(page).getByRole('button', { name: 'Предыдущие часы' });
  while (await earlier.isEnabled()) await earlier.click();
  // No wind at that time: nothing, not a zero.
  await expect(table.getByRole('row', { name: /^Ветер, м\/с/ }).getByRole('cell').first()).toHaveText('—');
  await expect(table.getByRole('columnheader').nth(1)).toContainText('срок уже прошёл');
});

test('an old forecast says so', async ({ page }) => {
  await open(page, MODEL, { status: 'stale' });
  await expect(bar(page)).toContainText(/Данные от .+, устарели/);
});

test('the date of a picture is that of the place', async ({ page }) => {
  const fake = await open(page, '/#at=43.24,76.92,9&l=days&p=satellite');
  await expect(sheet(page)).toContainText('В центре карты снимок от 4 июл. 2023');
  await expect(sheet(page)).toContainText('10 сент. 2026 г.: это место не снимали');
  await expect(sheet(page)).toContainText('до масштаба 12');
  await sheet(page).getByRole('radio', { name: /25 июн. 2019/ }).click();
  await expect.poll(() => fake.versions.at(-1)).toBe('1');
  await expect(sheet(page)).toContainText('В центре карты снимок от 25 июн. 2019');
  await expect(sheet(page)).not.toContainText('это место не снимали');
  await sheet(page).getByRole('radio', { name: 'Все даты' }).click();
  await expect(sheet(page).getByRole('radiogroup', { name: 'Дата', exact: true }).getByRole('radio')).toHaveCount(3);
  await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
  await expect(page.getByRole('region', { name: 'Снимок на карте' })).toContainText('25 июн. 2019');
});

for (const theme of THEMES)
  test(`the panels are readable and fit: ${theme}`, async ({ browser }) => {
    test.setTimeout(240_000);
    for (const [width, height] of SIZES) {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width, height }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      await open(page);
      await look(page, 'weather-bar');
      for (const [name, hash] of Object.entries({ weather: '#at=46.9,68.4,6&l=model_clouds&p=weather', 'weather-here': '#at=46.9,68.4,6&l=model_rain&here=46.9,68.4', satellite: '#at=43.24,76.92,9&l=days&p=satellite', 'satellite-bar': '#at=43.24,76.92,9&l=days' })) {
        await page.evaluate((h) => (location.hash = h), hash);
        if (!name.endsWith('bar')) await expect(sheet(page)).toBeVisible();
        await expect(page.locator('.jm-skeleton')).toHaveCount(0);
        await look(page, name);
      }
      const box = page.locator('.over').first();
      const [a, b] = [(await box.boundingBox())!, width < 720 ? await page.locator('.quick').boundingBox() : null];
      expect(a.x >= 0 && a.x + a.width <= width && (!b || a.y >= b.y + b.height)).toBe(true);
      await context.close();
    }
  });
