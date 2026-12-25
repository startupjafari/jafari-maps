/* The forecast of a model and the pictures by days: which time the map shows, that it is not an observation of now, and the
 * numbers of a place. The answers are of tests/fake-layers.ts. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers, modelLayer, pictureLayer } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const sheet = (p: Page) => p.locator('#sheet');
const bar = (p: Page) => p.getByRole('region', { name: 'Прогноз погоды на карте' });
const dock = (p: Page) => p.getByRole('region', { name: 'Время прогноза' });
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
  for (const name of ['Температура', 'Осадки']) await expect(bar(page).getByRole('button', { name, exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(dock(page)).toContainText(/\d\d:\d\d/);
  await expect(bar(page)).toContainText('Сумма осадков с');
  await expect.poll(() => new Set(fake.times.map((p) => p.get('layer')))).toEqual(new Set(['temperature', 'rain']));
  const first = fake.times[0]!.get('time')!;
  expect(Date.parse(first)).toBeGreaterThanOrEqual(Date.now() - 60_000);

  await dock(page).getByRole('button', { name: 'Позже' }).click();
  await expect.poll(() => Date.parse(fake.times.at(-1)!.get('time')!) - Date.parse(first)).toBe(21_600_000);
  await expect(dock(page)).not.toContainText('срок уже прошёл');
  const slider = dock(page).getByRole('slider', { name: /Прогноз на/ });
  await slider.focus();
  await page.keyboard.press('Home');
  await expect(dock(page)).toContainText('срок уже прошёл');
  await expect(dock(page).getByRole('button', { name: 'Раньше' })).toBeDisabled();
});

test('the times are played one after another to the last one', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, '/#at=46.9,68.4,6&l=model_temperature');
  const slider = dock(page).getByRole('slider', { name: /Прогноз на/ });
  await slider.focus();
  await page.keyboard.press('End');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');
  await expect(slider).toHaveValue('9');
  await dock(page).getByRole('button', { name: 'Проиграть по срокам' }).click();
  await expect(dock(page).getByRole('button', { name: 'Остановить' })).toBeVisible();
  await expect(slider).toHaveValue('11', { timeout: 60_000 });
  await expect(dock(page).getByRole('button', { name: 'Проиграть по срокам' })).toBeVisible();
  // From the last one it begins anew, and a touch of the slider stops it.
  await dock(page).getByRole('button', { name: 'Проиграть по срокам' }).click();
  await expect(slider).toHaveValue('0');
  await slider.focus();
  await page.keyboard.press('ArrowRight');
  await expect(dock(page).getByRole('button', { name: 'Проиграть по срокам' })).toBeVisible();
});

test('one quantity is chosen of those the server has', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,6&p=weather');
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
  expect(b.x + b.width, 'the card is on the left, the plate stays on the right').toBeLessThanOrEqual(a.x);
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

test('the sheet tells the weather in words', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,6&p=weather');
  await expect(page).toHaveURL(/l=model_temperature/);
  const brief = sheet(page).getByRole('region', { name: 'Погода в центре карты' });
  await expect(brief).toContainText(/\u2212\d+\s?°C/);
  await expect(brief).toContainText('Снег');
  await dock(page).getByRole('button', { name: 'Позже' }).click();
  await expect(brief).toContainText('юго-западный');
});

test('one press puts the weather on the map with all to choose, another takes it away', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,6');
  const button = page.locator('#mode-weather');
  await expect(button).toHaveAttribute('aria-pressed', 'false');
  await button.click();
  await expect(page).toHaveURL(/l=model_temperature/);
  await expect(sheet(page)).toBeHidden();
  const [d, m] = [(await dock(page).boundingBox())!, (await page.locator('#map').boundingBox())!];
  expect(Math.abs(d.x + d.width / 2 - (m.x + m.width / 2))).toBeLessThan(2);
  const slider = dock(page).getByRole('slider', { name: 'Прогноз на' });
  // A press on the name of a day, not only on the thin line.
  const day = dock(page).locator('.timeline__days > span:not(:empty)').last();
  const at = (await day.boundingBox())!;
  await page.mouse.click(at.x + at.width / 2, at.y + at.height / 2);
  await expect(day).toHaveAttribute('data-on', 'true');
  expect(Number(await slider.inputValue())).toBeGreaterThan(5);
  await bar(page).getByRole('button', { name: 'Облачность' }).click();
  await expect(page).toHaveURL(/l=model_clouds(&|$)/);
  await button.click();
  await expect(dock(page)).toBeHidden();
  await expect(page).not.toHaveURL(/model_/);
  // The one looked at last is there again.
  await button.click();
  await expect(page).toHaveURL(/l=model_clouds(&|$)/);
});

test('the number of the colour is under a resting mouse, of the time that is shown', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,6&l=model_temperature');
  await page.mouse.move(700, 420);
  const tip = page.locator('#map .jm-tip');
  await expect(tip).toHaveText(/^\u2212?\d+\u00A0°C$/);
  const old = await tip.textContent();
  await dock(page).getByRole('slider').focus();
  await page.keyboard.press('ArrowRight');
  await expect(tip).toHaveText(/°C$/);
  await expect(tip).not.toHaveText(old!);
});

test('pictures from space are not among the layers', async ({ page }) => {
  await open(page, '/#at=43.24,76.92,9&l=days&p=layers');
  await expect(sheet(page).getByRole('switch').first()).toBeVisible();
  await expect(sheet(page)).not.toContainText('Снимки');
  for (const name of ['Аналитика', 'Ситуационный центр', 'Погода']) await expect(sheet(page).getByRole('button', { name, exact: true })).toHaveCount(0);
});

for (const theme of THEMES)
  test(`the panels are readable and fit: ${theme}`, async ({ browser }) => {
    test.setTimeout(240_000);
    for (const [width, height] of SIZES) {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width, height }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      await open(page);
      await look(page, 'weather-bar');
      for (const [name, hash] of Object.entries({ weather: '#at=46.9,68.4,6&l=model_clouds&p=weather', 'weather-here': '#at=46.9,68.4,6&l=model_rain&here=46.9,68.4' })) {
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
