/* Terrain in the interface. Needs a running server whose dataset has terrain around Almaty. */
import { expect, type Page, test } from '@playwright/test';

const ALMATY = '#at=43.2389,76.9455,14';
/** From the lower city up to Medeu. */
const UPHILL = `${ALMATY}&p=route&by=foot&via=43.2389,76.9580;43.1578,77.0587`;
const NOTICE = 'produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all rights reserved';
const sheet = (p: Page) => p.locator('#sheet');
const metres = (s: string | null) => Number(s!.replace(/[^\d−-]/g, '').replace('−', '-'));

test.beforeEach(async ({ request }) => {
  const [d] = await (await request.get('/api/v1/datasets')).json();
  test.skip(!d?.terrain, 'the dataset has no terrain');
});
async function ready(page: Page, hash: string) {
  await page.goto(`/${hash}`);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}
/** Only the interface is under test: without the engine it opens at once. */
async function bare(page: Page, hash: string) {
  await page.route('**/*.wasm', (r) => r.abort());
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(`/${hash}`);
}

test('terrain switches are remembered; shading is on from the start', async ({ page }) => {
  await ready(page, `${ALMATY}&p=view`);
  const group = sheet(page).getByRole('group', { name: 'Рельеф' });
  const of = (name: string) => group.getByRole('switch', { name });
  await expect(of('Затенение склонов')).toBeChecked();
  await expect(of('Горизонтали')).not.toBeChecked();
  await expect(of('Объёмные горы')).not.toBeChecked();
  await expect(of('Объёмные горы')).toContainText('Видны при наклоне карты');
  await of('Затенение склонов').click();
  await of('Горизонтали').click();
  await page.reload();
  await expect(of('Затенение склонов')).not.toBeChecked();
  await expect(of('Горизонтали')).toBeChecked();
  // The globe is always smooth.
  await sheet(page).getByRole('radio', { name: 'Глобус' }).click();
  await expect(of('Объёмные горы')).toBeDisabled();
});

test('a dataset without terrain says nothing about it', async ({ page }) => {
  await page.route('**/api/v1/datasets', async (r) => {
    const list = await (await r.fetch()).json();
    for (const d of list) {
      d.terrain = null;
      d.attribution = d.attribution.filter((a: { text: string }) => !/copernicus/i.test(a.text));
    }
    await r.fulfill({ json: list });
  });
  let asked = 0;
  page.on('request', (r) => void (asked += Number(r.url().includes('/elevation'))));
  await bare(page, `${ALMATY}&p=view`);
  await expect(sheet(page).getByRole('group', { name: 'Показывать' })).toBeVisible();
  await expect(sheet(page).getByRole('group', { name: 'Рельеф' })).toHaveCount(0);
  await expect(page.locator('.credit')).not.toContainText('Copernicus');
  await page.locator('#mode-about').click();
  await expect(sheet(page)).toContainText('OpenStreetMap');
  await expect(sheet(page)).not.toContainText('Copernicus');
  await page.goto(`/${ALMATY}&here=43.2389,76.9455`);
  await expect(sheet(page).locator('ul .row').first()).toBeVisible();
  await expect(sheet(page)).not.toContainText('Высота над уровнем моря');
  expect(asked).toBe(0);
});

test('tells the height of a point and what it includes', async ({ page, request }) => {
  const [lon, lat] = [77.0587, 43.1578];
  const { heights } = await (await request.post('/api/v1/elevation', { data: { points: [[lon, lat]] } })).json();
  await bare(page, `${ALMATY}&here=${lat},${lon}`);
  const fact = sheet(page).locator('.fact', { hasText: 'Высота над уровнем моря' });
  await expect(fact).toContainText('≈');
  expect(metres((await fact.locator('dd').textContent())!.split('м')[0]!)).toBe(Math.round(heights[0]));
  await expect(fact).toContainText('среди домов и в лесу высота больше, чем у земли');
});

test('a peak shows its surveyed height once, other objects show the model', async ({ page, request }) => {
  const find = async (q: string, good: (attrs: Record<string, string>) => boolean) => {
    const { hits } = await (await request.get(`/api/v1/search?q=${encodeURIComponent(q)}&lang=ru&lat=43.1&lon=77.05&limit=20&bbox=76.1,43.05,77.9,43.9`)).json();
    for (const h of hits) {
      const card = await (await request.get(`/api/v1/features/kazakhstan/${h.id}?lang=ru`)).json();
      if (good(card.attrs)) return card;
    }
    throw new Error(`nothing suitable for ${q}`);
  };
  const peak = await find('пик', (a) => /^\d{4}(\.\d+)?$/.test(a.ele ?? ''));
  await bare(page, `${ALMATY}&o=${peak.id}`);
  const fact = sheet(page).locator('.fact', { hasText: 'Высота над уровнем моря' });
  await expect(fact).toHaveCount(1);
  expect(metres(await fact.locator('dd').textContent())).toBe(Math.round(Number(peak.attrs.ele)));
  await expect(fact).not.toContainText('≈');

  const cafe = await find('кафе', (a) => !a.ele);
  await page.goto('about:blank');
  await page.goto(`/${ALMATY}&o=${cafe.id}`);
  await expect(fact).toContainText('≈');
});

test('the elevation profile answers the pointer and the keyboard and marks the map', async ({ page }) => {
  await ready(page, UPHILL);
  const chart = sheet(page).getByRole('slider', { name: 'Профиль высот' });
  const now = sheet(page).locator('.profile__now');
  const mark = page.locator('.pin--track');
  await expect(chart).toHaveAccessibleDescription(/набор .+ спуск .+ над уровнем моря/);
  const [up, down, low, high] = (await sheet(page).locator('.climb dd').allTextContents()).map(metres) as [number, number, number, number];
  expect(high - low).toBeGreaterThan(400);
  // The way starts below and ends above.
  expect(up - down).toBeGreaterThan(400);
  await expect(mark).toHaveCount(0);
  const centre = await page.locator('.position').textContent();

  await chart.scrollIntoViewIfNeeded();
  const box = (await chart.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + 50);
  await expect(now).toHaveText(/^[\d\s]+\sм, [\d,]+\sкм от начала$/);
  await expect(mark).toHaveCount(1);
  await page.mouse.move(box.x + box.width / 2, box.y - 200);
  await expect(mark).toHaveCount(0);

  await page.keyboard.press('Tab');
  await chart.focus();
  await page.keyboard.press('Home');
  await expect(chart).toHaveAttribute('aria-valuenow', '0');
  const start = (await mark.boundingBox())!;
  const from = (await page.locator('.pin--pin').first().boundingBox())!;
  // The mark stands where the pin of the first point has its tip.
  expect(Math.hypot(start.x + start.width / 2 - from.x - from.width / 2, start.y + start.height / 2 - from.y - from.height)).toBeLessThan(25);
  await page.keyboard.press('ArrowRight');
  await expect(chart).not.toHaveAttribute('aria-valuenow', '0');
  await expect(chart).toHaveAttribute('aria-valuetext', /м, .+ от начала/);
  await page.keyboard.press('End');
  expect(await chart.getAttribute('aria-valuenow')).toBe(await chart.getAttribute('aria-valuemax'));
  // Escape puts the point away first and only then closes the sheet.
  await page.keyboard.press('Escape');
  await expect(mark).toHaveCount(0);
  await expect(sheet(page)).toBeVisible();
  expect(await page.locator('.position').textContent()).toBe(centre);
  await page.keyboard.press('Escape');
  await expect(sheet(page)).toBeHidden();
});

test('the line breaks where heights are unknown, and the time note is honest', async ({ page }) => {
  let relief = true;
  await page.route('**/api/v1/route?*', async (r) => {
    const body = await (await r.fetch()).json();
    for (const x of body.routes) {
      const n = x.elevation.height.length;
      x.elevation.height = x.elevation.height.map((h: number, i: number) => (i > n / 3 && i < n / 2 ? null : h));
      x.relief = relief;
    }
    await r.fulfill({ json: body });
  });
  await bare(page, UPHILL);
  await expect(sheet(page).locator('.profile__line')).toHaveCount(2);
  await expect(sheet(page)).toContainText('На части пути высота неизвестна');
  await expect(sheet(page)).toContainText('с учётом подъёмов и спусков');
  const chart = sheet(page).getByRole('slider', { name: 'Профиль высот' });
  await chart.scrollIntoViewIfNeeded();
  const box = (await chart.boundingBox())!;
  await page.mouse.move(box.x + 40 + (box.width - 40) * 0.42, box.y + 50);
  await expect(sheet(page).locator('.profile__now')).toContainText('Высота неизвестна');
  relief = false;
  await sheet(page).getByRole('radio', { name: 'Велосипед' }).click();
  await expect(sheet(page)).toContainText('без учёта рельефа');
  await sheet(page).getByRole('radio', { name: 'Авто' }).click();
  await expect(sheet(page)).toContainText('Без учёта пробок');
});

test('the credit on the map leads to the full notice', async ({ page }) => {
  await bare(page, ALMATY);
  await page.locator('.credit').getByRole('link', { name: 'Copernicus DEM © DLR, Airbus' }).click();
  await expect(sheet(page).getByText(NOTICE)).toBeVisible();
  await expect(sheet(page).getByText('do not incur any liability for any use of the Copernicus WorldDEM-30')).toBeVisible();
});

for (const width of [320, 360, 390, 430])
  test.describe(`phone ${width}`, () => {
    test.use({ viewport: { width, height: 780 }, hasTouch: true, isMobile: true });
    test('the credit takes two lines at most, clear of the language island', async ({ page }) => {
      await bare(page, ALMATY);
      const credit = page.locator('.credit');
      for (const name of ['© OpenStreetMap contributors', 'Copernicus DEM © DLR, Airbus']) await expect(credit.getByRole('link', { name })).toBeInViewport({ ratio: 1 });
      // Every source whose data is drawn stays named, however narrow the phone.
      const drawn = await (await page.request.get('/api/v1/datasets')).json();
      if (JSON.stringify(drawn).includes('Overture')) await expect(credit.getByRole('link', { name: 'Overture Maps' })).toBeInViewport({ ratio: 1 });
      const box = (await credit.boundingBox())!;
      expect(box.height).toBeLessThanOrEqual(40);
      expect(box.y + box.height).toBeLessThanOrEqual((await page.locator('.quick').boundingBox())!.y);
      await credit.getByRole('link', { name: 'Copernicus DEM' }).click();
      await expect(sheet(page).getByText(NOTICE)).toBeInViewport();
    });
    // The engine is slow here: one width is enough.
    if (width === 390) test('the ends of a route stand clear of the credit', async ({ page }) => {
      await ready(page, UPHILL);
      await expect(page.locator('.pin--pin')).toHaveCount(2);
      const credit = (await page.locator('.credit').boundingBox())!;
      await expect.poll(async () => Math.min(...(await Promise.all((await page.locator('.pin--pin').all()).map(async (e) => (await e.boundingBox())!.y))))).toBeGreaterThanOrEqual(credit.y + credit.height);
    });
    test('a finger reads the profile without scrolling the sheet sideways', async ({ page }) => {
      await bare(page, UPHILL);
      const chart = sheet(page).getByRole('slider', { name: 'Профиль высот' });
      await chart.scrollIntoViewIfNeeded();
      await chart.tap({ position: { x: 150, y: 60 } });
      await expect(sheet(page).locator('.profile__now')).toContainText('от начала');
      expect(await page.locator('.sheet__body').evaluate((e) => e.scrollWidth - e.clientWidth)).toBe(0);
    });
  });
