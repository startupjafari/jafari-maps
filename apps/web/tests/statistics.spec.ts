/* Official statistics on the map. The numbers here are round and made up for the test: five squares, not Kazakhstan.
 * The last part asks a real server that has the source. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';

const AT = '#at=43.24,76.94,9';
const names = (ru: string) => ({ ru, kk: ru, en: ru });
const sheet = (p: Page) => p.locator('#sheet');
const ready = async (p: Page) => {
  // The veil comes together with the map: before that it is "hidden" as well.
  await expect(p.locator('#map')).toBeAttached({ timeout: 30_000 });
  await expect(p.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
};
const LAYER = {
  id: 'stat', group: 'other', names: names('Официальная статистика'), origin: 'source', geometry: 'area', statistics: true, color: '#5f3dc4', icon: 'chart-column', min_zoom: 0, count: 12, version: '1', classes: [],
  categories: [{ id: 'region', names: names('Область'), count: 4, color: null }, { id: 'district', names: names('Район'), count: 1, color: null }],
  source: { id: 'stat', name: 'Бюро', names: names('Бюро'), license: 'LicenseRef-stat', attribution: 'Бюро статистики', url: 'https://example.org/terms' },
  time: { kind: 'reference', observed: null, fetched: '2026-12-24T00:00:00Z', fresh_for: 3888000 }, status: 'current', raster: null, legend: [],
};
const unit = (code: string, level: string, name: string, people: (number | null)[], density: (number | null)[], parent: string | null = '000000000') => ({
  code, level, parent, names: names(name), at: [76.94, 43.24], object: `r${code}`, area: level === 'country' ? 400 : 100, values: { population: people, ...(density.some((v) => v !== null) ? { density } : {}) },
});
const VALUES = {
  source: { id: 'stat', fetched: '2026-12-24T00:00:00Z' },
  map: { dataset: 'kz', version: '1', sources: [{ attribution: '© OpenStreetMap contributors' }] },
  indicators: [
    { id: 'population', names: names('Население'), unit: 'people', decimals: 0, period: 'start', about: {}, page: 'https://example.org/table', total: true, derived: null, years: [2025, 2026], levels: ['country', 'region', 'city', 'district'] },
    { id: 'density', names: names('Плотность'), unit: 'per_km2', decimals: 1, period: 'start', about: names('Население ÷ площадь.'), page: 'https://example.org/table', total: false, derived: { of: 'population', per: 'area', times: 1 }, years: [2025, 2026], levels: ['country', 'region', 'city'] },
  ],
  units: [
    unit('000000000', 'country', 'Страна', [900, 1000], [2.3, 2.5], null),
    unit('110000000', 'region', 'Западная область', [100, 200], [1, 2]),
    unit('150000000', 'region', 'Восточная область', [700, 800], [7, 8]),
    unit('190000000', 'region', 'Северная область', [100, null], [1, null]),
    unit('111000000', 'district', 'Первый район', [50, 60], [null, null], '110000000'),
  ],
};
const square = (x: number, y: number) => [[[[x, y], [x + 0.2, y], [x + 0.2, y + 0.2], [x, y + 0.2], [x, y]]]];
const BORDERS = {
  type: 'FeatureCollection',
  features: [['110000000', 76.7, 43.15], ['150000000', 76.95, 43.15], ['190000000', 76.7, 43.4], ['111000000', 76.7, 43.15]].map(([id, x, y]) => ({ type: 'Feature', id, properties: {}, geometry: { type: 'MultiPolygon', coordinates: square(x as number, y as number) } })),
};

async function open(page: Page, address = AT) {
  const asked: string[] = [];
  await new FakeLayers().install(page);
  await page.route('**/api/v1/catalog?*', (r) => r.fulfill({ json: { groups: [{ id: 'other', names: names('Другое') }], layers: [LAYER], preparing: false } }));
  await page.route('**/api/v1/statistics/**', (r) => {
    asked.push(new URL(r.request().url()).pathname);
    return r.fulfill({ json: r.request().url().includes('/borders') ? BORDERS : VALUES });
  });
  await page.route('**/api/v1/catalog/objects**', () => {
    throw new Error('statistics are not marks');
  });
  await page.goto(`/${address}`);
  await ready(page);
  return asked;
}

test('a layer of statistics colours the map and says everything in words', async ({ page }) => {
  const asked = await open(page);
  await page.locator('#mode-layers').click();
  await sheet(page).getByRole('switch', { name: 'Официальная статистика' }).click();
  await expect(page).toHaveURL(/l=stat/);
  const key = page.locator('.stat-key');
  await expect(key).toContainText('Плотность');
  await expect(key).toContainText('чел./км², на 1 января 2026 года');
  await expect(key).toContainText('Нет данных: 1');
  await expect(key).toContainText('Расчётный показатель');
  await sheet(page).getByRole('button', { name: 'Показатели и территории' }).click();
  await expect(sheet(page)).toContainText('По стране: 2,5');
  await expect(sheet(page)).toContainText('Границы и площади: © OpenStreetMap contributors');
  const rows = sheet(page).locator('.stat-row');
  await expect(rows).toHaveText([/^1Восточная область8,0$/, /^2Западная область2,0$/, /Северная область.*нет данных/]);

  // Another indicator, year and level live in the address.
  await sheet(page).getByRole('combobox', { name: 'Показатель' }).click();
  await page.getByRole('option', { name: 'Население' }).click();
  await sheet(page).getByRole('combobox', { name: 'Год' }).click();
  await page.getByRole('option', { name: 'на 1 января 2025 года' }).click();
  await sheet(page).getByRole('radio', { name: 'Районы' }).click();
  await expect(page).toHaveURL(/l=stat:population\.y2025\.district/);
  await expect(rows).toHaveText([/Первый районЗападная область50/]);
  await expect(sheet(page)).toContainText('Это количество, а не доля');
  expect(asked, 'the values and the borders once').toEqual(['/api/v1/statistics/stat', '/api/v1/statistics/stat/borders']);
});

test('borders that are still being prepared come by themselves', async ({ page }) => {
  await page.route('**/*.wasm', (r) => r.abort());
  await new FakeLayers().install(page);
  await page.route('**/api/v1/catalog?*', (r) => r.fulfill({ json: { groups: [{ id: 'other', names: names('Другое') }], layers: [LAYER], preparing: false } }));
  let [values, borders] = [0, 0];
  await page.route('**/api/v1/statistics/**', (r) => {
    const first = r.request().url().includes('/borders') ? borders++ < 2 : values++ < 1;
    if (first) return r.fulfill({ status: 503, headers: { 'retry-after': '2' }, json: { error: { code: 'preparing', message: '' } } });
    return r.fulfill({ json: r.request().url().includes('/borders') ? BORDERS : VALUES });
  });
  await page.goto(`/${AT}&p=stats&l=stat`);
  await expect(sheet(page).getByText('Карта повторит запрос сама')).toBeVisible();
  await expect(sheet(page).getByRole('button', { name: /Восточная область/ })).toBeVisible();
  // The list is there before the borders, and a wait for them is no failure.
  await expect(sheet(page).getByText('Границы не загрузились')).toHaveCount(0);
  await expect.poll(() => borders).toBe(3);
  await page.waitForTimeout(5000);
  expect([values, borders]).toEqual([2, 3]);
});

test('a territory under the mouse says its name and value', async ({ page }) => {
  await open(page, `${AT}&l=stat`);
  await expect(page.locator('.stat-key')).toBeVisible();
  const box = (await page.locator('#map').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2 + 60, box.y + box.height / 2 + 40);
  await expect(page.locator('#map > .jm-tip', { hasText: /область: \d/ })).toBeVisible({ timeout: 10_000 });
});

test('a list of choices outlives a scroll that does not move it', async ({ page }) => {
  await open(page, `${AT}&l=stat&p=stats`);
  await sheet(page).getByRole('combobox', { name: 'Показатель' }).click();
  // As the event of an earlier scroll that comes a frame late.
  await page.evaluate(() => document.querySelector('.sheet__body')!.dispatchEvent(new Event('scroll')));
  await page.getByRole('option', { name: 'Население' }).click({ timeout: 5000 });
  await expect(page).toHaveURL(/population/);
});

test('a territory is opened from the list and from the map, and compared with the country', async ({ page }) => {
  await open(page, `${AT}&l=stat&p=stats`);
  await sheet(page).getByRole('button', { name: /Западная область/ }).click();
  await expect(page).toHaveURL(/area=110000000/);
  await expect(sheet(page).getByRole('heading', { level: 2 })).toHaveText('Западная область');
  await expect(sheet(page)).toContainText('20 % от страны');
  await expect(sheet(page)).toContainText('на 20 % ниже, чем по стране');
  await expect(sheet(page)).toContainText('2 из 2 по величине');
  await sheet(page).getByRole('button', { name: 'Назад' }).click();
  await expect(sheet(page).getByRole('heading', { level: 2 })).toHaveText('Официальная статистика');
  // A place without a value: not a zero.
  await sheet(page).getByRole('button', { name: /Северная область/ }).click();
  await expect(sheet(page).locator('.fact[data-chosen]')).toHaveText(/Плотностьнет данных/);
});

test.describe('a real server', () => {
  test('all regions have a border and a value', async ({ page, request }) => {
    const catalog = await (await request.get('/api/v1/catalog')).json();
    const layer = catalog.layers?.find((l: { statistics?: boolean }) => l.statistics);
    test.skip(!layer || layer.status === 'empty', 'no statistics on this server');
    // After a start the borders are prepared for some minutes, and the server says so.
    await expect.poll(async () => (await request.get(`/api/v1/statistics/${layer.source.id}`)).status(), { timeout: 60_000 }).toBe(200);
    const v = await (await request.get(`/api/v1/statistics/${layer.source.id}`)).json();
    const b = await (await request.get(`/api/v1/statistics/${layer.source.id}/borders`)).json();
    expect(v.units.filter((u: { level: string }) => u.level === 'region')).toHaveLength(17);
    expect(v.units.filter((u: { level: string }) => u.level === 'city')).toHaveLength(3);
    expect(b.features).toHaveLength(v.units.length - 1);
    await page.goto(`/#at=48,67,4.5&l=${layer.id}&p=stats`);
    await ready(page);
    await expect(sheet(page).locator('.stat-row')).toHaveCount(20);
    await expect(sheet(page).locator('.stat-row', { hasText: 'нет данных' })).toHaveCount(0);
  });
});
