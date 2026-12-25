/* The sky and the Sun: day and night by the clock and by the link, what is only for the globe, the pictures the server may not have. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const AT = '#at=30,60,1.6';
const sheet = (p: Page) => p.locator('#sheet');
const tile = (p: Page, name: string) => sheet(p).getByRole('switch', { name });
const light = (p: Page, name: string) => sheet(p).getByRole('radiogroup', { name: 'Освещение' }).getByRole('radio', { name });
const ready = async (p: Page) => {
  await expect(p.locator('#map')).toBeAttached();
  await expect(p.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
};
const saved = (p: Page) => p.evaluate(() => JSON.parse(localStorage.getItem('jm.settings') ?? '{}').atmosphere);
const globe = (p: Page, more: object = {}) => p.addInitScript((s) => localStorage.getItem('jm.settings') ?? localStorage.setItem('jm.settings', JSON.stringify(s)), { projection: 'globe', ...more });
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

test('the Sun of the clock is kept, that of a moment is in the link', async ({ page }) => {
  await new FakeLayers().install(page);
  await globe(page);
  await page.goto(`/${AT}&p=view`);
  await ready(page);
  await expect(light(page, 'Ровное')).toBeChecked();
  await light(page, 'Сейчас').click();
  expect(await saved(page)).toMatchObject({ sun: 'now' });
  await expect(sheet(page)).toContainText('без огней городов');
  await light(page, 'Своё время').click();
  await sheet(page).getByLabel('Дата').fill('2026-06-21');
  await sheet(page).getByRole('slider', { name: 'Время' }).fill('720');
  await expect(page).toHaveURL(/t=2026-06-21T\d\d:\d\dZ/);
  await expect(sheet(page).getByRole('slider', { name: 'Время' })).toHaveAttribute('aria-valuetext', '12:00');
  await sheet(page).getByLabel('Дата').fill('1812-06-21');
  await expect(sheet(page).getByRole('alert')).toContainText('от 1900');
  await expect(page).toHaveURL(/t=2026-06-21/);
  await page.reload();
  await ready(page);
  await expect(light(page, 'Своё время')).toBeChecked();
  await light(page, 'Ровное').click();
  await expect(page).not.toHaveURL(/&t=/);
});

test('what is only for the globe says so', async ({ page }) => {
  await new FakeLayers().install(page);
  await page.goto(`/${AT}&p=view`);
  await ready(page);
  for (const name of ['Воздух', 'Звёзды', 'Снимок Земли', 'Вращение']) {
    await expect(tile(page, name)).toBeDisabled();
    await expect(tile(page, name)).toContainText('Только на глобусе');
  }
  await sheet(page).getByRole('radio', { name: 'Глобус' }).click();
  await tile(page, 'Воздух').click();
  await tile(page, 'Звёзды').click();
  expect(await saved(page)).toMatchObject({ haze: true, stars: true });
  await expect(tile(page, 'Снимок Земли')).toContainText('Нет на сервере');
  await sheet(page).getByRole('radio', { name: 'Экономное' }).click();
  await expect(tile(page, 'Воздух')).toContainText('Нет в экономном качестве');
  await expect(tile(page, 'Вращение')).toBeDisabled();
});

test('the pictures of the globe are asked for when they are to be seen, and named', async ({ page }) => {
  const fake = await withPictures(page);
  await globe(page);
  await page.goto(`/${AT}&p=view`);
  await ready(page);
  expect(fake.pictures).toBe(0);
  await tile(page, 'Снимок Земли').click();
  await expect.poll(() => fake.pictures).toBeGreaterThan(0);
  await expect(page.locator('.credit')).toContainText(/Голубой мрамор|Источники/);
  await light(page, 'Сейчас').click();
  await expect(sheet(page)).toContainText('снимок Black Marble, 2016');
  await expect(page.locator('.credit')).toContainText(/Чёрный мрамор|Источники/);
});

test('the globe turns until a hand is on it', async ({ page }) => {
  await new FakeLayers().install(page);
  await globe(page);
  await page.goto(`/${AT}&p=view`);
  await ready(page);
  await tile(page, 'Вращение').click();
  await expect(tile(page, 'Вращение')).toBeChecked();
  await page.waitForTimeout(2000);
  await expect(tile(page, 'Вращение')).toBeChecked();
  const box = (await page.locator('#map').boundingBox())!;
  await page.mouse.move(box.x + box.width - 150, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width - 190, box.y + box.height / 2, { steps: 4 });
  await page.mouse.up();
  await expect(tile(page, 'Вращение')).not.toBeChecked();
});

test('nothing turns for those who asked for less motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await new FakeLayers().install(page);
  await globe(page);
  await page.goto(`/${AT}&p=view`);
  await ready(page);
  await expect(tile(page, 'Вращение')).toBeDisabled();
  await expect(tile(page, 'Вращение')).toContainText('Движение отключено');
});

for (const theme of THEMES)
  for (const [width, height] of SIZES)
    test(`looks right: ${theme} ${width}`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme: theme });
      await withPictures(page);
      await globe(page, { atmosphere: { haze: true, stars: true } });
      await page.goto(`/${AT}&p=view&t=2026-12-25T14:00Z`);
      await ready(page);
      await light(page, 'Своё время').scrollIntoViewIfNeeded();
      await look(page, 'sky');
    });
