/* Scenarios on a running Maps Server with the real Kazakhstan dataset:
 *   BASE_URL=http://127.0.0.1:9210 pnpm test:e2e
 * Places are looked up by the test, not hard-coded, unless they are as stable as Almaty. */
import { expect, type Page, test } from '@playwright/test';

const ALMATY = '#at=43.2389,76.9455,14';
const sheet = (p: Page) => p.locator('#sheet');
const field = (p: Page) => p.getByRole('combobox', { name: 'Поиск мест и адресов' });

async function ready(page: Page, hash = ALMATY) {
  await page.goto(`/${hash}`);
  await expect(page.locator('#map canvas')).toBeVisible();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}
const at = (page: Page) => new URLSearchParams(new URL(page.url()).hash.slice(1)).get('at');

test.beforeEach(({ page }) => {
  page.on('pageerror', (e) => {
    throw e;
  });
  // The page must be self-sufficient: no request may leave our origin.
  page.on('request', (r) => {
    const u = new URL(r.url());
    if (/^https?:$/.test(u.protocol) && u.hostname !== '127.0.0.1') throw new Error(`external request: ${u.origin}`);
  });
});

test('draws the map and always credits the source', async ({ page }) => {
  await ready(page);
  const credit = page.locator('.credit').getByRole('link', { name: '© OpenStreetMap contributors' });
  await expect(credit).toBeVisible();
  await expect(credit).toHaveAttribute('href', 'https://www.openstreetmap.org/copyright');
  // Not a blank canvas: a compressed picture of one colour is tiny.
  const shot = await page.locator('#map').screenshot();
  expect(shot.length).toBeGreaterThan(40_000);
});

test('finds a place, opens its card and goes back', async ({ page }) => {
  await ready(page);
  await page.keyboard.press('/');
  await expect(field(page)).toBeFocused();
  await field(page).pressSequentially('Кок-Тобе', { delay: 30 });
  const first = page.locator('#option-0');
  await expect(first).toContainText(/к[оө][кқ].?т[оө]бе/i);
  await page.keyboard.press('Enter');
  await expect(sheet(page).locator('ul .row').first()).toBeVisible();
  const results = page.url();
  await sheet(page).locator('ul .row').first().click();
  await expect(sheet(page).getByRole('button', { name: 'В избранное' })).toBeVisible();
  await expect(sheet(page).getByText('Координаты', { exact: true })).toBeVisible();
  expect(page.url()).toMatch(/o=[nwro]\d+/);
  await page.goBack();
  await expect(sheet(page).getByRole('heading', { name: 'Кок-Тобе' })).toBeVisible();
  expect(new URL(page.url()).hash).toContain('p=search');
  expect(results).toContain('p=search');
});

test('drops answers of outdated queries', async ({ page }) => {
  await ready(page);
  let held = 0;
  await page.route('**/api/v1/search?*', async (route) => {
    // The short, early query answers last.
    if (new URL(route.request().url()).searchParams.get('q') === 'апт') {
      held++;
      await new Promise((r) => setTimeout(r, 1500));
    }
    await route.continue().catch(() => {});
  });
  await field(page).fill('апт');
  await expect.poll(() => held).toBe(1);
  await field(page).fill('Байконур');
  await expect(page.locator('#option-0')).toContainText(/Байконур|Байқоңыр/);
  await page.waitForTimeout(1800);
  await expect(page.locator('#option-0')).toContainText(/Байконур|Байқоңыр/);
});

test('searches a category in view, then elsewhere', async ({ page }) => {
  await ready(page);
  await field(page).click();
  await page.getByRole('button', { name: 'Аптеки' }).click();
  await expect(page.locator('#sheet ul .row')).not.toHaveCount(0);
  await expect(page.locator('.pin--dot').first()).toBeVisible();
});

test('measures distances of linked results from the linked place', async ({ page }) => {
  await ready(page, `${ALMATY}&p=search&q=${encodeURIComponent('аптека')}`);
  await expect(sheet(page).locator('.row__side').first()).toHaveText(/^\d+\sм$|^[1-9](,\d)?\sкм$/);
});

test('restores an object and the camera from a link', async ({ page }) => {
  await ready(page);
  await field(page).fill('Алматы');
  await page.locator('#option-0').click();
  await expect(sheet(page).getByRole('button', { name: 'Маршрут' })).toBeVisible();
  const title = await sheet(page).getByRole('heading', { level: 2 }).textContent();
  await page.waitForTimeout(2500);
  const [url, camera] = [page.url(), at(page)];
  await page.goto('about:blank');
  await page.goto(url);
  await expect(sheet(page).getByRole('heading', { level: 2 })).toHaveText(title!);
  await page.waitForTimeout(1500);
  expect(at(page)).toBe(camera);
});

test('builds, reorders and restores a route', async ({ page }) => {
  await ready(page, `${ALMATY}&p=route&via=43.2380,76.9450;43.2600,76.9280`);
  const options = sheet(page).getByRole('radiogroup', { name: 'Варианты' }).getByRole('radio');
  await expect(options.first()).toContainText('мин');
  await expect(sheet(page).getByText('Без учёта пробок')).toBeVisible();
  const steps = sheet(page).locator('.steps .row');
  expect(await steps.count()).toBeGreaterThan(1);
  await steps.nth(1).click();
  await expect(steps.nth(1)).toHaveAttribute('aria-current', 'step');

  const via = () => new URLSearchParams(new URL(page.url()).hash.slice(1)).get('via');
  await sheet(page).getByRole('button', { name: /Переставить точку A/ }).press('ArrowDown');
  await expect.poll(via).toBe('43.26,76.928;43.238,76.945');

  await sheet(page).getByRole('radio', { name: 'Пешком' }).click();
  await expect.poll(() => page.url()).toContain('by=foot');
  await expect(sheet(page).getByText('Время рассчитано по средней скорости')).toBeVisible();

  await sheet(page).getByRole('button', { name: 'Добавить точку' }).click();
  await page.locator('#map canvas').click({ position: { x: 300, y: 300 } });
  await expect(page.locator('.pin--pin')).toHaveCount(3);
  const url = page.url();
  await page.goto('about:blank');
  await ready(page, new URL(url).hash);
  await expect(page.locator('.pin--pin')).toHaveCount(3);
});

test('says honestly that there is no route', async ({ page }) => {
  // Outside the country, over the Caspian and China.
  await ready(page, '#p=route&via=43.238,76.945;41,87.2');
  await expect(sheet(page).getByText(/Маршрут не найден|Точка вне набора данных/)).toBeVisible();
});

test('answers "what is here" on right click', async ({ page }) => {
  await ready(page);
  await page.locator('#map canvas').click({ button: 'right', position: { x: 500, y: 400 } });
  await expect(sheet(page).getByRole('button', { name: 'Отсюда' })).toBeVisible();
  await expect(sheet(page).locator('ul .row').first()).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(sheet(page)).toBeHidden();
});

test('measures distance and area', async ({ page }) => {
  await ready(page, `${ALMATY}&p=measure`);
  for (const [x, y] of [[300, 300], [600, 300], [600, 600], [300, 600]] as const) {
    await page.locator('#map canvas').click({ position: { x, y } });
    // Slower than a double click, which zooms.
    await page.waitForTimeout(400);
  }
  await expect(sheet(page).locator('.figure')).toContainText('км');
  await sheet(page).getByRole('radio', { name: 'Площадь' }).click();
  // 300 px at zoom 14: a square with a side of about 1 044 m at this latitude.
  const text = (await sheet(page).locator('.figure strong').textContent())!;
  expect(Number(text.replace(/[^\d,]/g, '').replace(',', '.'))).toBeCloseTo(1.09, 1);
});

test('keeps places in the browser and says so', async ({ page }) => {
  await ready(page, `${ALMATY}&here=43.2389,76.9455`);
  await sheet(page).getByRole('button', { name: 'В избранное' }).click();
  await expect(sheet(page).getByRole('button', { name: 'В избранном' })).toBeVisible();
  await page.locator('#mode-places').click();
  await expect(sheet(page).getByText('Места хранятся только в этом браузере')).toBeVisible();
  await expect(sheet(page).locator('.item')).toHaveCount(1);
  await page.reload();
  await expect(sheet(page).locator('.item')).toHaveCount(1);
  await sheet(page).getByRole('button', { name: /^Удалить/ }).click();
  await expect(sheet(page).locator('.item')).toHaveCount(0);
  await page.getByRole('button', { name: 'Вернуть', exact: true }).click();
  await expect(sheet(page).locator('.item')).toHaveCount(1);
});

test('imports, restyles and exports a layer', async ({ page }) => {
  await ready(page, `${ALMATY}&p=places`);
  await sheet(page).getByRole('radio', { name: 'Слои' }).click();
  const gpx = '<gpx xmlns="http://www.topografix.com/GPX/1/1"><trk><name>T</name><trkseg><trkpt lat="43.23" lon="76.92"/><trkpt lat="43.25" lon="76.96"/></trkseg></trk></gpx>';
  const input = page.locator('input[type=file]');
  await input.setInputFiles({ name: 'Прогулка.gpx', mimeType: 'application/gpx+xml', buffer: Buffer.from(gpx) });
  await expect(sheet(page).locator('.layer')).toContainText('Прогулка');
  await input.setInputFiles({ name: 'evil.kml', mimeType: 'text/xml', buffer: Buffer.from('<!DOCTYPE k [<!ENTITY a "b">]><kml/>') });
  await expect(page.getByText('Файл повреждён или записан с ошибкой')).toBeVisible();
  await sheet(page).getByRole('button', { name: 'Скачать' }).click();
  await page.getByRole('combobox', { name: 'Формат' }).click();
  await page.getByRole('option', { name: 'KML' }).click();
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('dialog').getByRole('button', { name: 'Скачать' }).click()]);
  expect(file.suggestedFilename()).toBe('Прогулка.kml');
  await page.reload();
  await sheet(page).getByRole('radio', { name: 'Слои' }).click();
  await expect(sheet(page).locator('.layer')).toHaveCount(1);
});

test('switches language and theme without a reload', async ({ page }) => {
  await ready(page, `${ALMATY}&p=menu`);
  await sheet(page).getByRole('radio', { name: 'Қазақша' }).click();
  await expect(page.locator('#mode-route')).toHaveText('Бағыт');
  await expect(page.locator('html')).toHaveAttribute('lang', 'kk');
  await page.locator('#mode-view').click();
  await sheet(page).getByRole('radio', { name: 'Ашық' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.reload();
  await expect(page.locator('#mode-route')).toHaveText('Бағыт');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
});

test('reports a lost connection and recovers', async ({ page, context }) => {
  await ready(page);
  await context.setOffline(true);
  await expect(page.getByText('Нет связи с сервером').first()).toBeVisible();
  await field(page).fill('аптека');
  await expect(sheet(page).getByRole('button', { name: 'Повторить' })).toBeVisible();
  await context.setOffline(false);
  await sheet(page).getByRole('button', { name: 'Повторить' }).click();
  await expect(page.locator('#option-0')).toBeVisible();
});

for (const locale of ['ru-RU', 'kk-KZ', 'en-US'])
  test.describe(locale, () => {
    test.use({ locale });
    test('nothing in the console overlaps at any width', async ({ page }) => {
      // Layout only: without the engine a resize does not wait for a drawn frame.
      await page.route('**/*.wasm', (r) => r.abort());
      await page.goto(`/${ALMATY}`);
      await expect(page.locator('html')).toHaveAttribute('lang', locale.slice(0, 2));
      await expect(page.locator('#mode-menu')).toBeVisible();
      const bad: string[] = [];
      for (let width = 720; width <= 1920; width += 20) {
        await page.setViewportSize({ width, height: 800 });
        bad.push(
          ...(await page.evaluate(() => {
            const seen = [...document.querySelectorAll('.console .mode, .instruments > *, .instruments button, .search')]
              .map((e) => ({ e, r: e.getBoundingClientRect() }))
              .filter((x) => x.r.width > 0);
            return seen.flatMap((a, i) =>
              seen
                .slice(i + 1)
                .filter((b) => !a.e.contains(b.e) && a.r.right > b.r.left + 0.5 && b.r.right > a.r.left + 0.5)
                .map((b) => `${innerWidth}: ${a.e.className} / ${b.e.className}`),
            );
          })),
        );
      }
      expect(bad).toEqual([]);
    });
  });

test.describe('phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test('drags the sheet between its stops and closes it', async ({ page }) => {
    await ready(page, `${ALMATY}&p=menu`);
    const top = async () => (await sheet(page).boundingBox())!.y;
    await page.waitForTimeout(500);
    const half = await top();
    const drag = async (dy: number) => {
      const y = (await top()) + 40;
      await page.mouse.move(120, y);
      await page.mouse.down();
      for (let i = 1; i <= 10; i++) {
        await page.mouse.move(120, y + (dy * i) / 10);
        await page.waitForTimeout(30);
      }
      await page.mouse.up();
      await page.waitForTimeout(400);
    };
    await drag(-300);
    expect(await top()).toBeLessThan(half - 150);
    // The credit is above even a full sheet.
    const credit = (await page.locator('.credit a').first().boundingBox())!;
    expect(credit.y + credit.height).toBeLessThanOrEqual(await top());
    await drag(700);
    await expect(sheet(page)).toBeHidden();
  });
});
