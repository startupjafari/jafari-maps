/* What is around: the nearest pharmacy, what is open, how many, what is at a point. The objects are made up, so that the hours are known. */
import { expect, type Page, test } from '@playwright/test';

type At = [number, number];
const ALMATY: At = [76.95, 43.24];
const card = (p: Page) => p.locator('.nano__answer');
const thing = (i: number, name: string | null, attrs = {}) => ({
  id: `n${i + 1}`, dataset: 'kazakhstan', layer: 'pharmacies', category: 'pharmacy', name, address: `улица Абая ${i + 1}, Алматы`, position: [ALMATY[0] + 0.002 * (i + 1), ALMATY[1]], bbox: null,
  distance: 160 * (i + 1), along: null, attrs, size: null,
});
const ALL = [thing(0, 'Садыхан', { opening_hours: 'off' }), thing(1, 'Биосфера', { opening_hours: '24/7' }), thing(2, null)];

async function open(page: Page, hash = '#at=43.24,76.95,14') {
  const sent: Record<string, unknown>[] = [];
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/around$/, (r) => {
    const body = r.request().postDataJSON();
    sent.push(body);
    const hits = body.layers[0].id === 'pharmacies' ? ALL : [];
    return r.fulfill({ json: { hits: hits.slice(0, body.limit), total: hits.length, by: {}, length: null, countries: { kazakhstan: ['KZ'] } } });
  });
  await page.route(/\/api\/v1\/matrix/, (r) => r.fulfill({ json: { durations: [[0, 300, 200, 400]], distances: [[0, 420, 260, 560]], waypoints: [] } }));
  await page.route(/\/api\/v1\/reverse\?/, (r) => r.fulfill({ json: { hits: [{ id: 'w9', class: 'building', name: 'Дом 5', address: 'улица Сатпаева 5, Алматы', position: ALMATY, bbox: null, distance: 3, score: 1 }] } }));
  await page.route(/\/api\/v1\/features\//, (r) => r.fulfill({ json: { id: 'w9', class: 'building', name: 'Дом 5', names: {}, position: ALMATY, bbox: null, address: 'улица Сатпаева 5, Алматы', attrs: {} } }));
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(`/${hash}`);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(page.locator('#nano-input')).toBeFocused();
  return sent;
}
const ask = async (page: Page, text: string) => {
  await page.locator('#nano-input').fill(text);
  await page.locator('#nano-input').press('Enter');
  await expect(card(page)).toBeVisible({ timeout: 30_000 });
};

test('the nearest pharmacy goes by the road, and unknown hours are not "closed"', async ({ page }) => {
  const sent = await open(page);
  await ask(page, 'ближайшая аптека');
  // The second one is nearer by road.
  await expect(card(page).locator('h2')).toHaveText(/Ближе всего: Биосфера, 260\sм/);
  const rows = card(page).locator('.answer__rows li');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toContainText('круглосуточно');
  await expect(rows.nth(2)).toContainText('часы неизвестны');
  await expect(card(page)).toContainText('Искал от центра карты');
  expect(sent[0]).toMatchObject({ layers: [{ id: 'pharmacies' }], radius: 1500 });
  await card(page).getByRole('button', { name: 'Маршрут' }).click();
  await expect(page).toHaveURL(/via=/);
});

test('what is open now names only what is known to be open', async ({ page }) => {
  await open(page);
  await ask(page, 'какие аптеки открыты сейчас');
  await expect(card(page).locator('h2')).toHaveText('Сейчас открыто: Биосфера');
  await expect(card(page).locator('.answer__rows li')).toHaveCount(1);
  await expect(card(page)).toContainText('часы на карте не указаны');
});

test('a press on the map answers what is there', async ({ page }) => {
  await open(page);
  await ask(page, 'что это?');
  await expect(card(page).locator('h2')).toHaveText('Нажмите на карту');
  // Drawn on the CPU, the first frames hold a press for so long that it is no click any more.
  await page.waitForTimeout(4000);
  const map = (await page.locator('#map').boundingBox())!;
  await page.mouse.click(map.x + map.width * 0.8, map.y + map.height * 0.4);
  await expect(card(page).locator('h2')).toHaveText('Дом 5');
  await expect(card(page)).toContainText('улица Сатпаева 5');
});

test('an area is asked for when none is drawn', async ({ page }) => {
  await open(page);
  await ask(page, 'аптеки в выделенной области');
  await expect(card(page).locator('h2')).toHaveText('Сначала нарисуйте область');
});

test('on a phone the map reaches the edge and a long request is seen in three lines', async ({ page }) => {
  await page.setViewportSize({ width: 412, height: 860 });
  await open(page);
  const field = page.locator('#nano-input');
  const one = (await field.boundingBox())!.height;
  await field.fill('найди круглосуточную аптеку недалеко от центра города, чтобы можно было дойти пешком, и покажи дорогу до неё от вокзала');
  const three = (await field.boundingBox())!.height;
  expect(three).toBeGreaterThan(one + 40);
  expect(await field.evaluate((e) => e.scrollHeight - e.clientHeight)).toBeLessThanOrEqual(24);
  await ask(page, 'ближайшая аптека');
  const map = (await page.locator('#map').boundingBox())!;
  if (await page.evaluate(() => document.documentElement.hasAttribute('data-show'))) expect(Math.round(map.y + map.height)).toBe(860);
});
