/* Counts by cells, flows and the wind: that the words and numbers of the interface are those of the answers, and that what is
 * missing is said. The answers are made here. */
import { expect, type Page, type Route, test } from '@playwright/test';
import { FakeLayers, modelLayer } from './fake-layers';
import { look, SIZES, THEMES } from './look';

type Json = Record<string, unknown>;
const sheet = (p: Page) => p.locator('#sheet');
const bar = (p: Page) => p.getByRole('region', { name: 'Аналитика на карте' });
const AT = '/#at=43.24,76.9,11';
/** Cells of Almaty of resolution 8; the first is the largest. */
const CELLS = ['8820e60a11fffff', '8820e60a13fffff', '8820e60a15fffff', '8820e60a17fffff'];
const UNITS: Record<string, string> = { count: 'count', density: 'per_km2', per_thousand: 'per_1000_people', population: 'people', population_density: 'people_per_km2' };

class Counts {
  asked: (Json & { measure: string; layers: Json[]; bbox: number[] })[] = [];
  tags: (string | undefined)[] = [];
  extra: Json = {};
  refuse = false;
  async install(page: Page, fake = new FakeLayers()) {
    await fake.install(page);
    await page.route('**/api/v1/analytics/hexes', (r: Route) => {
      const body = r.request().postDataJSON() as Counts['asked'][number];
      this.asked.push(body);
      this.tags.push(r.request().headers()['if-none-match']);
      if (this.refuse) return r.fulfill({ status: 409, json: { error: { code: 'no_population_data', message: '' } } });
      const one = body.bbox[2]! - body.bbox[0]! < 0.001;
      const values = one ? [120] : [120, 30, 3, 1];
      return r.fulfill({
        headers: { etag: `"${this.asked.length}"` },
        json: { cells: one ? [CELLS[0]] : CELLS, values, unit: UNITS[body.measure], resolution: 8, max: 120, total: one ? 120 : 154, layers: body.layers.map((l) => ({ id: l.id, total: 60 })), partial: false, truncated: false, estimated: false, sources: [{ id: 'osm', observed: '2026-12-14T01:00:00Z' }], ...(one ? {} : this.extra) },
      });
    });
  }
}
async function open(page: Page, hash: string, extra: Json = {}) {
  const counts = new Counts();
  counts.extra = extra;
  await counts.install(page);
  await page.goto(AT + hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return counts;
}

test('objects are counted with the filters of their layers, and the legend has the numbers of the answer', async ({ page }) => {
  const counts = await open(page, '&p=layers&l=education:school');
  await page.locator('#mode-analytics').click();
  await expect(sheet(page)).toContainText('Что показать на карте?');
  expect(counts.asked).toHaveLength(0);

  await sheet(page).getByRole('button', { name: 'Посчитать то, что включено на карте' }).click();
  await expect.poll(() => counts.asked.length).toBe(1);
  // What was on the map is what is counted first.
  expect(counts.asked[0]).toMatchObject({ measure: 'count', resolution: 'auto', layers: [{ id: 'education', categories: ['school'] }] });
  const legend = sheet(page).getByRole('list', { name: 'объектов в ячейке' });
  await expect(legend.getByRole('listitem').first()).toContainText('120');
  await expect(sheet(page)).toContainText('154 объекта');
  await expect(sheet(page)).toContainText('OpenStreetMap, 14 дек. 2026');

  await sheet(page).getByText('Другие слои или несколько сразу').click();
  await sheet(page).getByRole('switch', { name: 'Аптеки' }).click();
  await expect.poll(() => counts.asked.at(-1)!.layers.map((l) => l.id)).toEqual(['education', 'pharmacies']);
  await sheet(page).getByRole('radio', { name: /На 1000 жителей/ }).click();
  await expect(sheet(page).getByRole('heading', { name: 'Цвета на карте: объектов на 1000 жителей' })).toBeVisible();
  await expect(page).toHaveURL(/an=cells\.per_thousand&al=education:school,pharmacies/);

  // Closed, the panel leaves its colours with their numbers on the map.
  await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
  await expect(bar(page)).toContainText('Больше всего: 120 на 1000 жителей');
  await bar(page).getByRole('button', { name: 'Убрать подсчёт с карты' }).click();
  await expect(bar(page)).toBeHidden();
  await expect(page).not.toHaveURL(/an=/);
});

test('one press answers the question, and the plate names what was asked', async ({ page }) => {
  const counts = await open(page, '');
  await page.locator('#mode-analytics').click();
  await sheet(page).getByRole('radio', { name: 'Где живут люди' }).click();
  await expect.poll(() => counts.asked.at(-1)?.measure).toBe('population');
  await sheet(page).getByRole('radio', { name: 'Аптеки' }).click();
  await expect.poll(() => counts.asked.at(-1)).toMatchObject({ measure: 'count', layers: [{ id: 'pharmacies' }] });
  await expect(sheet(page)).toContainText('154 объекта');
  await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
  await expect(bar(page).getByRole('button', { name: /^Аптеки/ })).toBeVisible();
});

test('with nothing to count there is no plate on the map', async ({ page }) => {
  await open(page, '&an=cells.count');
  await expect(page.locator('#mode-analytics')).toHaveAttribute('aria-pressed', 'false');
  await expect(bar(page)).toBeHidden();
  await page.goto(AT + '&p=analytics&an=cells.count&al=pharmacies');
  await expect(sheet(page)).toContainText('154 объекта');
  await sheet(page).getByText('Другие слои или несколько сразу').click();
  await sheet(page).getByRole('switch', { name: 'Аптеки' }).click();
  await expect(page).not.toHaveURL(/an=/);
  await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
  await expect(bar(page)).toBeHidden();
});

test('the same question is asked with the tag of its answer', async ({ page }) => {
  const counts = await open(page, '&p=analytics&an=cells.count&al=food');
  await expect(sheet(page)).toContainText('154 объекта');
  await sheet(page).getByRole('radio', { name: /^На км²/ }).click();
  await expect.poll(() => counts.asked.length).toBe(2);
  await sheet(page).getByRole('radio', { name: /^Сколько всего/ }).click();
  await expect.poll(() => counts.tags).toEqual([undefined, undefined, '"1"']);
});

test('heat has no numbers, and what the answer is not sure of is said', async ({ page }) => {
  await open(page, '&p=analytics&an=heat.population', { estimated: true, partial: true, truncated: true, without_people: 23 });
  await expect(sheet(page)).toContainText('Цвет относительный');
  await expect(sheet(page).getByRole('listitem').filter({ hasText: 'ячеек' })).toHaveCount(0);
  await expect(sheet(page).getByRole('radio', { name: /^На км²/ })).toHaveCount(0);
  for (const s of ['Оценка: источник знает жителей', 'Часть стран ещё готовится', 'посчитаны не все', 'Не показано: 23 объекта']) await expect(sheet(page)).toContainText(s);
});

test('without a source of population the map names what to install', async ({ page }) => {
  const counts = new Counts();
  counts.refuse = true;
  await counts.install(page);
  await page.goto(`${AT}&p=analytics&an=cells.population`);
  await expect(sheet(page)).toContainText('Нет данных о населении', { timeout: 90_000 });
  await expect(sheet(page)).toContainText('Население Казахстана, шестиугольники 400 м (Kontur)');
  // A refusal is not asked for again and again.
  const n = counts.asked.length;
  await page.waitForTimeout(3000);
  expect(counts.asked).toHaveLength(n);
});

test('a click on a cell opens its numbers', async ({ page }) => {
  const counts = await open(page, '&an=cells.count&al=education,food');
  await expect(bar(page)).toContainText('Больше всего: 120 объектов');
  // The first cell, 43.2423 76.9295: 86 pixels to the east of the centre at zoom 11.
  const box = (await page.locator('#map').boundingBox())!;
  const cell = sheet(page).getByRole('region', { name: 'Выбранная ячейка' });
  // The words are there a moment before the picture.
  await expect(async () => {
    await page.mouse.click(box.x + box.width / 2 + 86, box.y + box.height / 2 - 6);
    await expect(cell).toContainText('8820e60a11fffff', { timeout: 2000 });
  }).toPass();
  await expect(cell).toContainText('120 чел. на км²');
  expect(counts.asked.filter((a) => a.resolution === 8).map((a) => a.measure).sort()).toEqual(['count', 'density', 'per_thousand', 'population', 'population_density']);
  await cell.getByRole('button', { name: 'Закрыть ячейку' }).click();
  await expect(cell).toBeHidden();
});

test('without a layer of lines there are no flows, only what they need', async ({ page }) => {
  await open(page, '&p=analytics');
  await sheet(page).getByText('Потоки из своих данных').click();
  await expect(sheet(page)).toContainText('Таких слоёв пока нет');
  await sheet(page).getByRole('button', { name: 'Открыть «Места»' }).click();
  await expect(sheet(page).getByRole('heading', { name: 'Места', exact: true })).toBeVisible();
});

/** 2 × 2 numbers of a steady wind from the west. */
function field(): Buffer {
  const b = Buffer.alloc(48 + 16);
  b.write('JFL1', 0, 'latin1');
  b.writeUInt8(2, 4);
  [60, 40, 88, 56].forEach((v, i) => b.writeDoubleLE(v, 8 + i * 8));
  b.writeUInt16LE(2, 40);
  b.writeUInt16LE(2, 42);
  b.writeFloatLE(0.01, 44);
  for (let i = 0; i < 4; i++) b.writeInt16LE(800, 48 + i * 2);
  return b;
}
test('the wind is of the time of the forecast, and is not shown when there is none', async ({ page }) => {
  const fake = new FakeLayers();
  fake.layers.push(modelLayer('temperature', 'Прогноз: температура'), modelLayer('wind', 'Прогноз: ветер'));
  await fake.install(page);
  const times: string[] = [];
  let empty = false;
  await page.route(/\/api\/v1\/sources\/model\/fields\//, (r) => {
    const u = new URL(r.request().url());
    expect(u.pathname).toMatch(/\/fields\/7\/wind$/);
    times.push(u.searchParams.get('time')!);
    return empty ? r.fulfill({ status: 204 }) : r.fulfill({ contentType: 'application/x-jafari-field', body: field() });
  });
  await page.goto('/#at=46.9,68.4,6&p=weather&l=model_temperature');
  const wind = sheet(page).getByRole('checkbox', { name: /Движение ветра/ }).or(sheet(page).getByRole('switch', { name: /Движение ветра/ }));
  await expect(wind).toBeVisible({ timeout: 90_000 });
  expect(times).toHaveLength(0);
  await wind.click();
  await expect(sheet(page)).toContainText('Чем быстрее частицы');
  const seen = () => fake.times.at(-1)!.get('time');
  expect(Date.parse(times[0]!)).toBe(Date.parse(seen()!));
  empty = true;
  await page.getByRole('region', { name: 'Время прогноза' }).getByRole('button', { name: 'Позже' }).click();
  await expect(sheet(page)).toContainText('у модели нет ветра');
  expect(Date.parse(times.at(-1)!) - Date.parse(times[0]!)).toBe(21_600_000);
  // The choice is kept, and what stands still is drawn with arrows.
  empty = false;
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.reload();
  await expect(sheet(page)).toContainText('10 м/с', { timeout: 90_000 });
});

for (const theme of THEMES)
  for (const [width, height] of SIZES)
    test(`the panel and the card are readable, ${theme} ${width}`, async ({ page }) => {
      await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
      await page.setViewportSize({ width, height });
      await open(page, '&p=analytics&an=cells.count&al=food,education', { estimated: true });
      await expect(sheet(page)).toContainText('154 объекта');
      await look(page, 'analytics');
      await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
      await expect(bar(page)).toContainText('120 объектов');
      await look(page, 'analytics-bar');
    });
