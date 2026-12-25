import { expect, type Page, test } from '@playwright/test';
import { Fake, fakeRun, fakeSource, fakeVersion } from './fake';
import { look, SIZES, THEMES } from './look';

const MB = 1024 * 1024;
const block = (p: Page, name: string) => p.getByRole('region', { name, exact: true });
const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const layer = (name: string) => ({ layer: name, days: 3, first: '2024-06-01', last: '2026-09-10', tiles: 1200, bytes: 90 * MB });

function server() {
  const fake = new Fake();
  fake.sources = [
    fakeSource('hls', 'Снимки по датам', { status: 'local', tiles: 850, current: fakeVersion(9, 850, true), last_run: fakeRun(1) }, { shape: 'raster', theme: 'satellite', request: { format: 'png', urls: ['https://example.org/{day}/{z}/{y}/{x}.png'] }, raster: { layer: 'HLS', min_zoom: 8, max_zoom: 12, since: '2020-01-01' } }),
    fakeSource('model', 'Прогноз погоды', { model: { hours: 96, extra: false, has_extra: true, usual: 96, most: 360 }, last_run: fakeRun(1, { bytes: 40 * MB }) }, { shape: 'raster', theme: 'weather', kind: 'forecast', grid: { steps: Array.from({ length: 61 }, (_, i) => i * 6) } }),
  ];
  fake.pictures = [
    { file: 'cities.sqlite', bytes: 90 * MB, changed: '2026-12-20T00:00:00Z', error: null, layers: [layer('HLS_L30')], sources: ['hls'] },
    { file: 'broken.sqlite', bytes: 10, changed: '2026-12-20T00:00:00Z', error: 'bad_format', layers: [], sources: [] },
    { file: 'foreign.sqlite', bytes: 5 * MB, changed: '2026-12-20T00:00:00Z', error: null, layers: [layer('SOMETHING')], sources: [] },
  ];
  return fake;
}

test('a file of pictures: what is in it, installation, the result', async ({ page }) => {
  const fake = server();
  await fake.install(page);
  await page.goto('/#admin=updates');
  const files = block(page, 'Файлы снимков');
  const row = (s: string) => files.getByRole('row').filter({ hasText: s });
  await expect(row('broken.sqlite')).toContainText('Это не файл снимков');
  await expect(row('broken.sqlite').getByRole('button', { name: /^Просмотреть/ })).toBeDisabled();
  await row('foreign.sqlite').getByRole('button', { name: /^Просмотреть/ }).click();
  await expect(dialog(page)).toContainText('не совпадают ни с одним источником');
  await expect(dialog(page).getByRole('button', { name: 'Установить снимки' })).toHaveCount(0);
  await page.keyboard.press('Escape');

  await row('cities.sqlite').getByRole('button', { name: /^Просмотреть/ }).click();
  await expect(dialog(page)).toContainText('HLS_L30');
  await expect(dialog(page)).toContainText('Снимки по датам');
  await dialog(page).getByRole('button', { name: 'Установить снимки' }).click();
  await expect(page.getByText('cities.sqlite: снимки установлены')).toBeVisible({ timeout: 20_000 });
  expect(fake.log).toEqual(['POST jobs {"kind":"pictures","file":"cities.sqlite","source":"hls"}']);
});

test('a source of pictures loads one day, a model has its depth', async ({ page }) => {
  const fake = server();
  await fake.install(page);
  await page.goto('/#admin=sources&src=hls');
  const day = page.getByLabel(/Дата снимка/);
  await day.fill('2019-05-01');
  await page.getByRole('button', { name: 'Загрузить', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Выберите дату, за которую у источника есть снимки');
  expect(fake.log).toEqual([]);
  await day.fill('2024-06-01');
  await page.getByRole('button', { name: 'Загрузить', exact: true }).click();
  await expect.poll(() => fake.log.at(-1)).toMatch(/^POST sources\/hls\/sync.*2024-06-01/);

  await page.goto('/#admin=sources&src=model');
  await page.getByRole('switch', { name: /^Ярусы облаков/ }).click();
  await expect.poll(() => fake.log.at(-1)).toBe('PATCH sources/model {"model":{"hours":96,"extra":true}}');
  await expect(page.getByLabel(/Дата снимка/)).toHaveCount(0);
});

test('without the right to manage neither is offered', async ({ page }) => {
  const fake = server();
  fake.manageable = false;
  await fake.install(page);
  await page.goto('/#admin=sources&src=model');
  await expect(page.getByRole('switch', { name: /^Ярусы облаков/ })).toBeDisabled();
  await page.goto('/#admin=sources&src=hls');
  await expect(page.getByLabel(/Дата снимка/)).toBeDisabled();
  await page.goto('/#admin=updates');
  await expect(block(page, 'Файлы снимков')).toHaveCount(0);
});

for (const colorScheme of THEMES)
  test(`${colorScheme}: files, settings and the window are readable and fit`, async ({ page }) => {
    test.slow();
    await page.emulateMedia({ colorScheme });
    await server().install(page);
    for (const [width, height] of SIZES) {
      await page.setViewportSize({ width, height });
      await page.goto('/#admin=updates');
      const button = block(page, 'Файлы снимков').getByRole('button', { name: /^Просмотреть и установить: cities/ });
      await button.scrollIntoViewIfNeeded();
      await look(page, 'pictures');
      await button.click();
      await look(page, 'pictures-window');
      await page.keyboard.press('Escape');
      for (const id of ['hls', 'model']) {
        await page.goto(`/#admin=sources&src=${id}`);
        await expect(page.locator('.settings__row').first()).toBeVisible();
        await look(page, `pictures-${id}`);
      }
    }
  });
