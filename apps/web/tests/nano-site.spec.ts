/* Where to open a pharmacy: the marks on the map, the best places with their numbers, two side by side, and what the map does not know. Cells are true ones, people and pharmacies in them are made up. */
import { readFileSync } from 'node:fs';
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

type At = [number, number];
const CELLS = JSON.parse(readFileSync(new URL('./fixtures/site-cells.json', import.meta.url), 'utf8')) as { cells: string[]; centres: At[] };
const ALMATY: At = [76.95, 43.24];
const card = (p: Page) => p.locator('.nano__answer');
const metres = ([a, b]: At, [c, d]: At) => Math.hypot((c - a) * 111_320 * Math.cos((b * Math.PI) / 180), (d - b) * 111_320);

/** Busiest in the middle of the window, pharmacies in its west. `poor`: as if nobody had put them on the map. */
async function open(page: Page, { poor = false, code = '' } = {}) {
  const sent: { url: string; body: { groups: { id: string }[]; radius: number; bbox: number[] } }[] = [];
  const middle = ALMATY;
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/search\?/, (r) => {
    const q = new URL(r.request().url()).searchParams.get('q')!;
    const hit = { id: q, class: 'city', name: 'Алматы', address: 'Казахстан', position: ALMATY, bbox: [76.75, 43.05, 77.15, 43.4], distance: null, score: 1 };
    return r.fulfill({ json: { hits: /алмат/i.test(q) ? [hit] : [] } });
  });
  await page.route(/\/api\/v1\/reverse\?/, (r) => {
    const at = new URL(r.request().url()).searchParams;
    const position: At = [Number(at.get('lon')), Number(at.get('lat'))];
    const side = position[0] < middle[0] ? 'Западный' : 'Восточный';
    return r.fulfill({ json: { hits: [{ id: `${position}`, class: 'building', name: `улица Абая ${Math.round(position[1] * 1000) % 100}`, address: `${side} район, Алматы`, position, bbox: null, distance: 12, score: 1 }] } });
  });
  await page.route(/\/api\/v1\/analytics\/sites/, (r) => {
    sent.push({ url: r.request().url(), body: r.request().postDataJSON() });
    if (code) return r.fulfill({ status: 409, json: { error: { code, message: code } } });
    const people = CELLS.centres.map((c) => Math.max(0, 12_000 - metres(c, middle) * 3));
    const rivals = CELLS.centres.map((c) => (poor || c[0] >= middle[0] ? 0 : 6));
    const near = CELLS.centres.map(() => 4);
    return r.fulfill({ json: { ...CELLS, resolution: 9, radius: 700, own: people.map((n) => Math.round(n / 15)), people, counts: { rivals, stops: near, shops: near, health: near }, nearest: rivals.map((n) => (n ? 120 : null)), totals: { rivals: poor ? 1 : 300, stops: 900, shops: 700, health: 90 }, population: 2_000_000, estimated: true, sources: ['kontur-population'] } });
  });
  await page.route(/\/api\/v1\/analytics\/hexes/, (r) => {
    const people = r.request().postDataJSON().measure === 'population';
    return r.fulfill({ json: { cells: [CELLS.cells[0]], values: [1], unit: 'count', resolution: 6, max: 1, total: people ? 900_000 : 200, layers: [], partial: false, truncated: false, estimated: false, sources: [] } });
  });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/#at=43.24,76.95,10');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(page.locator('#nano-input')).toBeFocused();
  return sent;
}
const ask = async (page: Page, text: string) => {
  await page.locator('#nano-input').fill(text);
  await page.locator('#nano-input').press('Enter');
  await expect(card(page)).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.nano')).toHaveAttribute('data-phase', 'done', { timeout: 60_000 });
};

test('the best places with why, side by side, and what is not known', async ({ page }) => {
  const sent = await open(page);
  await ask(page, 'где открыть аптеку в Алматы?');
  expect(sent).toHaveLength(1);
  expect(sent[0]!.body.groups.map((g) => g.id)).toEqual(['rivals', 'stops', 'shops', 'health']);
  expect(sent[0]!.body.radius).toBe(700);
  const c = card(page);
  await expect(c.getByRole('heading')).toContainText('Где открыть аптеку: Алматы, лучше всего Восточный район, улица Абая');
  await expect(c).toContainText('жителей в 700 м');
  await expect(c).toContainText('аптек рядом: 0');
  await expect(c).toContainText('Аренду, спрос, доходы жителей, поток людей и планы конкурентов карта не знает');
  await expect(c).toContainText('список может быть неполным');
  await expect(c).toContainText('жителей рядом 40 %, жителей на одно такое место 35 %, что приводит людей (остановки, магазины, клиники) 25 %');
  await expect(c).not.toContainText('Осторожно');
  const n = await c.locator('.site__list li').count();
  expect(n).toBeGreaterThanOrEqual(2);
  await expect(page.locator('.pin--pin')).toHaveCount(n);
  // The mark goes down along the list.
  const marks = (await c.locator('.site__mark').allTextContents()).map(Number);
  expect([...marks].sort((a, b) => b - a)).toEqual(marks);

  const last = c.locator('.site__list button').last();
  await last.click();
  await expect(last).toHaveAttribute('aria-pressed', 'true');
  await expect(c.getByRole('table')).toContainText(`№\u00A0${n}`);
  await expect(c.getByRole('table')).toContainText('дальше 700 м');

  const [csv] = await Promise.all([page.waitForEvent('download'), c.getByRole('button', { name: 'Скачать CSV' }).click()]);
  const lines = readFileSync(await csv.path(), 'utf8').trim().split('\r\n');
  expect(lines).toHaveLength(n + 1);
  expect(lines[1]).toContain('1;Восточный район, улица Абая');
});

test('a cell pressed on the map is compared with the best place', async ({ page }) => {
  await open(page);
  await ask(page, 'где открыть аптеку в Алматы?');
  await card(page).locator('.site__list button').first().click();
  await page.waitForTimeout(1500);
  const box = (await page.locator('canvas').first().boundingBox())!;
  // Beside the pin, to the west of it.
  await page.mouse.click(box.x + box.width * 0.62, box.y + box.height * 0.7);
  await expect(card(page).getByRole('table')).toContainText('Выбранная точка');
});

test('few of them on the map: the advice is called weak', async ({ page }) => {
  await open(page, { poor: true });
  await ask(page, 'где не хватает аптек в Алматы');
  await expect(card(page).getByRole('heading')).toContainText('уверенно не сказать');
  await expect(card(page)).toContainText('Осторожно: аптек на карте здесь почти нет');
});

test('what cannot be told is said', async ({ page }) => {
  await open(page, { code: 'no_population_data' });
  await ask(page, 'где открыть аптеку в Алматы?');
  await expect(card(page)).toContainText('Нет данных о жителях');
  await ask(page, 'где открыть аптеку в Неведомске?');
  await expect(card(page)).toContainText('Не нашёл: Неведомск');
});

for (const theme of THEMES)
  test(`looks well: ${theme}`, async ({ page }) => {
    test.setTimeout(240_000);
    await page.emulateMedia({ colorScheme: theme });
    for (const [width, height] of [[412, 860], [1280, 720]] as const) {
      await page.setViewportSize({ width, height });
      await open(page);
      await ask(page, 'где открыть аптеку в Алматы?');
      await page.waitForTimeout(2500);
      await look(page, `site-${width}`);
      await card(page).locator('.site__how').scrollIntoViewIfNeeded();
      await look(page, `site-${width}-end`);
      await page.reload();
    }
  });
