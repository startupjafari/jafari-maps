/* One map of several countries, docs/WORLD.md. Needs a server with `world-base` and
 * at least Kazakhstan, Kyrgyzstan and Monaco:  BASE_URL=… pnpm test:e2e world */
import { expect, type Page, test } from '@playwright/test';
import { look } from './look';

const sheet = (p: Page) => p.locator('#sheet');
const field = (p: Page) => p.getByRole('combobox', { name: 'Поиск мест и адресов' });
const center = (p: Page) => (new URLSearchParams(new URL(p.url()).hash.slice(1)).get('at') ?? '').split(',').map(Number);

async function ready(page: Page, hash: string) {
  await page.goto(`/${hash}`);
  await expect(page.locator('#map canvas')).toBeVisible();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}

test.beforeEach(async ({ request, page }) => {
  const r = await request.get('/api/v1/world');
  test.skip(!r.ok(), 'no world on this server');
  page.on('pageerror', (e) => {
    throw e;
  });
});

test('lists the countries and goes to one without changing the map', async ({ page }) => {
  await ready(page, '#at=43.2389,76.9455,12&p=about');
  await expect(sheet(page).getByRole('heading', { name: 'Страны на карте' })).toBeVisible();
  const monaco = sheet(page).locator('.countries li', { hasText: 'Монако' });
  await monaco.locator('summary').click();
  await expect(monaco.getByText('ODbL')).toBeVisible();
  await look(page, 'world-about');
  await monaco.getByRole('button', { name: 'Показать на карте' }).click();
  await expect.poll(() => center(page)[1]).toBeCloseTo(7.42, 0);
});

test('an old link to a country opens the world there', async ({ page }) => {
  const tiles: string[] = [];
  page.on('request', (r) => r.url().includes('/tiles/') && tiles.push(r.url()));
  await ready(page, '#d=monaco');
  await expect.poll(() => tiles.some((t) => t.includes('/tiles/world/'))).toBe(true);
  await expect.poll(() => center(page)[0] ?? 43.7).toBeCloseTo(43.7, 0);
});

test('says when a country is not installed, but not at sea', async ({ page }) => {
  // A server with the whole world lacks no country, so there the answer about Paris is that of a server without France.
  await page.route('**/api/v1/world/at?*', async (r) => {
    const answer = await r.fetch();
    const region = await answer.json();
    const paris = new URL(r.request().url()).searchParams.get('lat')!.startsWith('48.8');
    await r.fulfill({ response: answer, json: paris && region.dataset ? { dataset: null, names: null, country: { ru: 'Франция', kk: 'Франция', en: 'France' }, routing: false } : region });
  });
  await ready(page, '#at=48.8566,2.3522,11');
  await expect(page.getByText(/Франция: подробной карты нет/)).toBeVisible();
  await look(page, 'world-missing');
  await ready(page, '#at=30.0,-40.0,9');
  await page.reload();
  await page.waitForTimeout(3000);
  await expect(page.getByText(/подробной карты нет/)).toHaveCount(0);
});

test('finds places of other countries and opens their cards', async ({ page }) => {
  await ready(page, '#at=43.2389,76.9455,12');
  await field(page).fill('Бишкек');
  await expect(page.locator('#option-0')).toContainText('Бишкек');
  await page.locator('#option-0').click();
  await expect(sheet(page).getByText('Координаты', { exact: true })).toBeVisible();
  await expect.poll(() => center(page)[0]).toBeCloseTo(42.87, 0);
  // The address alone must be enough to open the card again.
  await page.reload();
  await expect(sheet(page).getByText('Координаты', { exact: true })).toBeVisible();
});

test('goes over the border and says what is not known about it', async ({ page }) => {
  await ready(page, '#at=43.05,75.6,8&p=route&via=43.2389,76.9455;42.8746,74.5698');
  await expect(sheet(page).getByText(/Граница: Казахстан → Кыргызстан/)).toBeVisible({ timeout: 60_000 });
  await expect(sheet(page).getByText(/проверьте до поездки/i)).toBeVisible();
  await look(page, 'world-route');
});

test('a link to a missing object says so in the title too', async ({ page }) => {
  await ready(page, '#at=43.24,76.9,10&o=n1&p=object');
  await expect(sheet(page).getByRole('heading', { name: 'Объект не найден' })).toBeVisible();
  await expect(sheet(page)).not.toContainText('Сервер не смог ответить');
  await look(page, 'world-gone');
});

test('a bicycle is not offered to avoid motorways, and the choice waits for the car', async ({ page }) => {
  await ready(page, '#at=43.24,76.93,13&p=route&by=bicycle&no=motorway&via=43.2389,76.9455;43.2565,76.9285');
  const tile = sheet(page).getByRole('switch', { name: 'Автомагистрали' });
  await expect(tile).toBeDisabled();
  const asked = page.waitForRequest((r) => r.url().includes('/route') && r.method() === 'POST');
  await sheet(page).getByText('Авто', { exact: true }).click();
  expect((await asked).postDataJSON().avoid).toEqual(['motorway']);
  await expect(tile).toBeEnabled();
});

test('counts of only some of the maps say so', async ({ page }) => {
  await page.route('**/api/v1/catalog?*', async (r) => {
    const answer = await r.fetch();
    await r.fulfill({ response: answer, json: { ...(await answer.json()), preparing: false, counted: [3, 218] } });
  });
  await ready(page, '#at=43.24,76.9,12&p=layers');
  await expect(sheet(page).getByText('Объекты посчитаны на картах: 3 из 218.')).toBeVisible();
  await expect(sheet(page).getByText(/^пока \d/).first()).toBeVisible();
  await look(page, 'world-counted');
});
