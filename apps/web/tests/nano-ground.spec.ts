/* What is counted on the ground and around branches. The heights and the people here are made up: a slope and an even town. */
import { expect, type Page, test } from '@playwright/test';

type At = [number, number];
const PLACES = new URL('./fixtures/vymyshlennye-filialy.xlsx', import.meta.url).pathname;
/** Ten thousand real cells of H3: the last five digits of one are counted through. */
const cellOf = (i: number) => {
  let c = BigInt('0x8928308280fffff');
  for (let r = 9, n = i; r > 4; r--, n = Math.floor(n / 7)) {
    const at = BigInt((15 - r) * 3);
    c = (c & ~(7n << at)) | (BigInt(n % 7) << at);
  }
  return c.toString(16);
};
const card = (p: Page) => p.locator('.nano__answer');
const heading = (p: Page) => card(p).getByRole('heading').first();

async function open(page: Page, hash = '#at=43.24,76.95,14') {
  const sent: { url: string; body: string }[] = [];
  page.on('request', (r) => r.url().includes('/api/v1/') && sent.push({ url: r.url(), body: r.postData() ?? '' }));
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/ground\?/, (r) => {
    const { columns, rows, bbox, cover } = r.request().postDataJSON() as { columns: number; rows: number; bbox: number[]; cover: boolean };
    // Ten per cent up to the east.
    const wide = (bbox[2]! - bbox[0]!) * 111_195 * Math.cos((43.24 * Math.PI) / 180);
    const heights = Array.from({ length: columns * rows }, (_, i) => Math.round(8000 + (((i % columns) + 0.5) / columns) * wide));
    return r.fulfill({ json: { columns, rows, bbox, heights, terrain_zoom: 12, cover: cover ? '0'.repeat(columns * rows) : null, cover_zoom: cover ? 14 : null } });
  });
  await page.route(/\/api\/v1\/analytics\/sites/, (r) => {
    const [w, s] = (r.request().postDataJSON() as { bbox: [number, number, number, number] }).bbox;
    const centres = Array.from({ length: 10_000 }, (_, i): At => [w + ((i % 100) + 0.5) * 0.005, s + (Math.floor(i / 100) + 0.5) * 0.004]);
    const of = (v: number) => centres.map(() => v);
    return r.fulfill({ json: { resolution: 9, radius: 200, cells: centres.map((_, i) => cellOf(i)), centres, own: of(100), people: of(1000), counts: { none: of(0) }, nearest: centres.map(() => null), totals: {}, population: 1e6, estimated: false, sources: [] } });
  });
  page.on('pageerror', (e) => console.log('page error:', e.message));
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
const press = async (page: Page, all: At[]) => {
  for (const [x, y] of all) {
    await page.mouse.click(x, y);
    // Two quick presses would be a double one.
    await page.waitForTimeout(400);
  }
};

test('a plot is drawn, dug to a level and measured again when that changes', async ({ page }) => {
  await open(page);
  await ask(page, 'посчитай объём выемки и насыпи');
  await expect(card(page)).toContainText('Обведите участок');
  // Drawn on the CPU, the first frames hold a press for so long that it is no click any more.
  await page.waitForTimeout(4000);
  await press(page, [[700, 250], [900, 250], [900, 420], [700, 420]]);
  await expect(heading(page)).toContainText(/Вынуть .*м³, насыпать .*м³/, { timeout: 20_000 });
  // As much is cut as is filled until a level is given.
  const both = (await heading(page).innerText()).match(/[\d\s\u00A0]+(?=\s*м³)/g)!.map((x) => Number(x.replace(/\D/g, '')));
  expect(both[0]).toBeGreaterThan(1000);
  expect(Math.abs(both[0]! - both[1]!)).toBeLessThan(both[0]! * 0.05);
  await card(page).getByLabel('Отметка').fill('100');
  await expect(heading(page)).toContainText(/насыпать 0/, { timeout: 20_000 });
  await card(page).getByRole('button', { name: 'Начать заново' }).click();
  await expect(card(page)).toContainText('Обведите участок');
});

test('two points give a way that can be priced anew, and an old server is told so', async ({ page }) => {
  await open(page);
  await ask(page, 'проложи кабель');
  // As above: until the first frames are drawn a press is too long for a click.
  await page.waitForTimeout(4000);
  await press(page, [[700, 250], [900, 420]]);
  await expect(heading(page)).toContainText('Трасса кабеля', { timeout: 20_000 });
  await card(page).getByLabel('Каждые 10 % уклона').fill('0');
  await expect(card(page)).toContainText('Почти прямая', { timeout: 20_000 });
  await page.unroute(/\/api\/v1\/ground\?/);
  await page.route(/\/api\/v1\/ground\?/, (r) => r.fulfill({ status: 404, json: { error: { code: 'not_found', message: 'no such object' } } }));
  await ask(page, 'что видно с этой точки в радиусе 7 км');
  await expect(card(page)).toContainText('Сервер этого пока не умеет', { timeout: 20_000 });
});

test('a building stands where it was drawn and is there next time', async ({ page }) => {
  await open(page, '#at=43.24,76.95,17');
  await ask(page, 'построй здание 9 этажей');
  // As above: until the first frames are drawn a press is too long for a click.
  await page.waitForTimeout(4000);
  await press(page, [[700, 250], [900, 250], [900, 420]]);
  await expect(heading(page)).toContainText('27', { timeout: 20_000 });
  await ask(page, 'покажи мой 3D проект здания');
  await expect(heading(page)).toContainText('27');
  await card(page).getByRole('button', { name: 'Удалить проект' }).click();
  await expect(card(page)).toContainText('Обведите участок');
  expect(await page.evaluate(() => localStorage.getItem('jm.nano.house'))).toBeNull();
});

test('branches of a file: circles at once, roads only when it is allowed', async ({ page }) => {
  const sent = await open(page);
  await page.route(/\/api\/v1\/reach\?/, (r) => {
    const { point: [x, y] } = r.request().postDataJSON() as { point: At };
    const ring = [[x - 0.02, y - 0.02], [x + 0.02, y - 0.02], [x + 0.02, y + 0.02], [x - 0.02, y + 0.02], [x - 0.02, y - 0.02]];
    return r.fulfill({ json: { waypoint: null, zones: [{ minutes: 10, area: 1, geometry: { type: 'MultiPolygon', coordinates: [[ring]] } }], resolution: 50, datasets: [] } });
  });
  await page.locator('.nano__line input[type=file]').setInputFiles(PLACES);
  await expect(page.getByRole('region', { name: 'Свой файл на карте' })).toContainText('на карте 24', { timeout: 20_000 });
  sent.length = 0;
  await page.route(/\/api\/v1\/search\?/, (r) => r.fulfill({ json: { hits: [{ id: 'a', class: 'city', name: 'Алматы', address: '', position: [76.95, 43.24], bbox: [76.7, 43.1, 77.2, 43.4], distance: null, score: 1 }] } }));
  await ask(page, 'зона охвата филиалов в Алматы');
  await expect(heading(page)).toContainText('В зонах филиалов', { timeout: 30_000 });
  await expect(card(page)).toContainText('без учёта дорог');
  await expect(card(page)).toContainText('а не адреса');
  expect(sent.filter((r) => r.url.includes('/reach') || r.url.includes('/matrix'))).toEqual([]);
  await card(page).getByRole('button', { name: 'Посчитать по дорогам' }).click();
  await expect(card(page)).toContainText('по дорогам, без пробок', { timeout: 30_000 });
  expect(sent.filter((r) => r.url.includes('/reach')).length).toBeGreaterThan(1);
  await ask(page, 'что будет, если закрыть филиал «Сункар»');
  await expect(heading(page)).toContainText('Без филиала', { timeout: 30_000 });
});
