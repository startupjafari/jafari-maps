/* Themes of the map: the choice, the address, the settings of older versions, and what a theme lacks. The catalogue is written here:
 * a server with or without pictures from space cannot be ordered. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const AT = '#at=43.2389,76.9455,12';
const sheet = (p: Page) => p.locator('#sheet');
const column = (p: Page) => p.locator('#styles');
const openColumn = async (p: Page) => {
  await p.locator('#mode-view').hover();
  await expect(column(p)).toBeVisible();
};
const style = (p: Page, name: string) => column(p).getByRole('radiogroup', { name: 'Тема' }).getByRole('radio', { name, exact: true });
const html = (p: Page) => p.locator('html');
const ready = async (p: Page) => {
  await expect(p.locator('#map')).toBeAttached();
  await expect(p.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
};
const saved = (p: Page) => p.evaluate(() => JSON.parse(localStorage.getItem('jm.settings') ?? '{}'));
const PICTURE = {
  id: 'space', group: 'nature', theme: 'satellite', names: { ru: 'Земля из космоса' }, origin: 'source', geometry: 'raster', color: '#5c7cfa', icon: 'satellite', min_zoom: 0, count: 0, categories: [], legend: [],
  source: { id: 'space', name: 'Земля из космоса', license: 'LicenseRef-test', attribution: 'Космическая служба', url: 'https://example.org/licence' },
  time: { kind: 'reference', observed: '2026-08-01T00:00:00Z', fetched: '2026-12-22T09:00:00Z' }, status: 'current', version: '1', raster: { version: 1, min_zoom: 0, max_zoom: 8, bbox: [-180, -85, 180, 85] },
};
const withPicture = async (p: Page) => {
  const fake = new FakeLayers();
  fake.layers.push(PICTURE);
  await fake.install(p);
  return fake;
};

test('a theme is chosen by mouse and keys, kept, and written into the link', async ({ page }) => {
  const fake = await withPicture(page);
  await page.goto(`/${AT}`);
  await ready(page);
  await openColumn(page);
  await expect(style(page, 'Системная')).toBeChecked();
  await style(page, 'Рельеф').click();
  await expect(html(page)).toHaveAttribute('data-theme', 'light');
  await expect(page).toHaveURL(/st=terrain/);
  await page.keyboard.press('ArrowRight');
  await expect(style(page, 'Монохром')).toBeChecked();
  await expect(style(page, 'Монохром')).toBeFocused();
  await style(page, 'Спутник').click();
  await expect.poll(() => fake.pictures).toBeGreaterThan(0);
  await expect(column(page)).toContainText('Снимок: Земля из космоса');
  await expect(page.locator('.credit')).toContainText(/Космическая служба|Источники/);
  expect(await saved(page)).toMatchObject({ style: 'satellite', theme: 'dark' });
  await style(page, 'Светлая').click();
  await expect(page).not.toHaveURL(/st=/);
  await page.reload();
  await ready(page);
  await openColumn(page);
  await expect(style(page, 'Светлая')).toBeChecked();
});

test('the link shows its theme and leaves the settings alone', async ({ page }) => {
  await page.goto(`/${AT}&st=tactical`);
  await ready(page);
  await openColumn(page);
  await expect(style(page, 'Тактическая')).toBeChecked();
  // Nothing was chosen here, so nothing is written down either.
  expect((await saved(page)).style ?? 'system').toBe('system');
  await page.locator('#mode-layers').click();
  await page.goBack();
  await openColumn(page);
  await expect(style(page, 'Тактическая')).toBeChecked();
});

test('without a picture from space Satellite is closed and says why', async ({ page }) => {
  await new FakeLayers().install(page);
  await page.goto(`/${AT}&st=satellite`);
  await ready(page);
  await openColumn(page);
  await expect(style(page, 'Спутник')).toBeDisabled();
  await expect(style(page, 'Спутник')).toHaveAccessibleDescription(/нет спутниковых снимков.*показана тёмная карта/);
  await expect(style(page, 'Тёмная')).toBeChecked();
  await style(page, 'Светлая').click();
  await page.keyboard.press('ArrowRight');
  await expect(style(page, 'Тактическая'), 'the keys step over it').toBeChecked();
});

for (const [theme, name] of [['light', 'Светлая'], ['dark', 'Тёмная'], ['system', 'Системная']] as const)
  test(`settings saved before the themes: ${theme}`, async ({ page }) => {
    await page.addInitScript((v) => localStorage.getItem('jm.settings') ?? localStorage.setItem('jm.settings', JSON.stringify({ theme: v })), theme);
    await page.goto(`/${AT}`);
    await ready(page);
    await openColumn(page);
    await expect(style(page, name)).toBeChecked();
    await expect(html(page)).toHaveAttribute('data-theme', theme === 'light' ? 'light' : 'dark');
  });

for (const theme of THEMES)
  for (const [width, height] of SIZES)
    test(`look: ${theme}, ${width} px`, async ({ browser }) => {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width, height }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      await new FakeLayers().install(page);
      await page.goto(`/${AT}`);
      await ready(page);
  await openColumn(page);
      await expect(style(page, 'Спутник')).toBeDisabled();
      await look(page, `styles-${theme}-${width}`);
      await context.close();
    });

test('the column comes with the mouse, goes with it, and opens by a press of a key', async ({ page }) => {
  await page.goto(`/${AT}&p=view`);
  await ready(page);
  // The tool of old links is gone: the map opens without a sheet.
  await expect(sheet(page)).toBeHidden();
  await expect(page.locator('.modes').getByRole('button', { name: 'Вид' })).toHaveCount(0);
  await openColumn(page);
  await style(page, 'Рельеф').hover();
  await page.waitForTimeout(400);
  await expect(column(page), 'the gap can be crossed').toBeVisible();
  await page.mouse.move(400, 400);
  await expect(column(page)).toBeHidden();
  await page.locator('#mode-view').focus();
  await page.keyboard.press('Enter');
  await expect(style(page, 'Системная')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(column(page)).toBeHidden();
  await expect(page.locator('#mode-view')).toBeFocused();
});

test.describe('a finger', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test('opens the column by a press and closes it by a press beside', async ({ page }) => {
    await page.goto(`/${AT}`);
    await ready(page);
    await page.locator('#mode-view').tap();
    await style(page, 'Светлая').tap();
    await expect(html(page)).toHaveAttribute('data-theme', 'light');
    await expect(column(page)).toBeInViewport({ ratio: 1 });
    await page.touchscreen.tap(60, 300);
    await expect(column(page)).toBeHidden();
  });
});
