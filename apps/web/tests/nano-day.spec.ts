/* Many places in one day: the order, the hours, what does not fit, and the files. The roads here are straight lines at a speed that is told. */
import { readFileSync } from 'node:fs';
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

type At = [number, number];
const TOWNS: Record<string, At> = { Алматы: [76.95, 43.24], Талгар: [77.24, 43.3], Каскелен: [76.62, 43.2], Конаев: [77.08, 43.87] };
const PLACES = new URL('./fixtures/vymyshlennye-filialy.xlsx', import.meta.url).pathname;
const card = (p: Page) => p.locator('.nano__answer');
const row = (p: Page, n: number) => card(p).getByRole('listitem').nth(n);

const metres = ([a, b]: At, [c, d]: At) => Math.hypot((c - a) * 111_320 * Math.cos((b * Math.PI) / 180), (d - b) * 111_320);
/** `kmh`: how fast everybody drives. `alone`: a place without a road. */
async function open(page: Page, { kmh = 60, alone = null as At | null, still = true, crowded = '' } = {}) {
  const sent: { url: string; body: string }[] = [];
  let asked = 0;
  page.on('request', (r) => r.method() === 'POST' && sent.push({ url: r.url(), body: r.postData() ?? '' }));
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/search\?/, (r) => {
    const q = new URL(r.request().url()).searchParams.get('q')!;
    const at = TOWNS[q];
    // Has no time at first, and for one name never.
    if (crowded && q === 'Неведомск') return r.fulfill({ json: { hits: [], partial: true } });
    if (q === crowded && ++asked < 2) return r.fulfill({ json: { hits: [{ id: 's', class: 'train_station', name: 'Талгар-1', address: '', position: [70, 50], bbox: null, distance: null, score: 0.9 }], partial: true } });
    return r.fulfill({ json: { hits: at ? [{ id: q, class: 'city', name: q, address: 'Казахстан', position: at, bbox: null, distance: null, score: 1 }] : [] } });
  });
  await page.route(/\/api\/v1\/matrix\?/, (r) => {
    const { points, sources } = r.request().postDataJSON() as { points: At[]; sources: number[] };
    const none = (p: At) => !!alone && metres(p, alone) < 10;
    const way = (k: number) => sources.map((s) => points.map((p) => (none(p) || none(points[s]!) ? null : metres(points[s]!, p) * k)));
    return r.fulfill({ json: { distances: way(1), durations: way(3.6 / kmh), waypoints: points.map((p) => (none(p) ? null : { position: p, distance: 3, name: '' })) } });
  });
  await page.route(/\/api\/v1\/route\?/, (r) => {
    const { points } = r.request().postDataJSON() as { points: At[] };
    const legs = points.slice(1).map((p, i) => ({ distance: metres(points[i]!, p), duration: (metres(points[i]!, p) * 3.6) / kmh, steps: [] }));
    const sum = (k: 'distance' | 'duration') => legs.reduce((s, l) => s + l[k], 0);
    return r.fulfill({ json: { routes: [{ distance: sum('distance'), duration: sum('duration'), geometry: points, bbox: [76, 43, 78, 44], legs, elevation: null }], waypoints: points.map((position) => ({ position, distance: 3, name: '' })) } });
  });
  // A storm waits in Конаев.
  await page.route(/\/forecast\?/, (r) => {
    const windy = Number(new URL(r.request().url()).searchParams.get('lat')) > 43.8;
    const now = Math.floor(Date.now() / 10_800_000) * 10_800_000;
    const times = Array.from({ length: 40 }, (_, i) => ({ at: new Date(now + i * 10_800_000).toISOString(), values: { temperature: { value: -5 }, wind: { value: 5 }, gusts: { value: windy ? 27 : 8 }, precipitation: { value: 0 } } }));
    return r.fulfill({ json: { id: 'm', names: { ru: 'ECMWF' }, kind: 'forecast', issued: new Date(now).toISOString(), fetched: new Date(now).toISOString(), fresh_for: 129600, status: 'current', fields: [{ id: 'temperature', names: { ru: 'Температура' }, unit: '°C' }], times, source: { id: 'm', name: 'ECMWF', attribution: '© ECMWF' } } });
  });
  if (still) await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/#at=43.3,76.9,9');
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

test('towns in the best order, with hours, weather, files and the route', async ({ page }) => {
  await open(page);
  await ask(page, 'Как лучше объехать Алматы, Конаев, Талгар и Каскелен завтра, начать из Алматы, выезд в 9:00, по 30 минут на точку и вернуться в начало');
  await expect(card(page).getByRole('heading')).toContainText('Объезд 3 точек');
  await expect(card(page)).toContainText('Выезд в 09:00, Алматы');
  await expect(card(page)).toContainText('Пробок в данных нет');
  await expect(card(page)).toContainText('Опасная погода: Конаев');
  await expect(card(page).getByRole('listitem')).toHaveCount(5);
  // Whichever way round, Конаев is not between the two others that lie by the city.
  await expect(row(page, 0)).toContainText('1. Алматы');
  await expect(row(page, 1)).toContainText(/\d\d:\d\d–\d\d:\d\d/);
  await expect(page.locator('.pin--pin')).toHaveCount(4);

  const [csv] = await Promise.all([page.waitForEvent('download'), card(page).getByRole('button', { name: 'Скачать CSV' }).click()]);
  const lines = readFileSync(await csv.path(), 'utf8').trim().split('\r\n');
  expect(lines).toHaveLength(6);
  expect(lines[1]).toContain('1;Алматы;09:00;09:00;;;-5;43,24;76,95');
  const [pdf] = await Promise.all([page.waitForEvent('download'), card(page).getByRole('button', { name: 'Отчёт PDF' }).click()]);
  const bytes = readFileSync(await pdf.path());
  expect(bytes.subarray(0, 5).toString()).toBe('%PDF-');
  expect(bytes.length).toBeGreaterThan(20_000);
  if (process.env.SHOTS) await pdf.saveAs(`${process.env.SHOTS}/day.pdf`);

  await card(page).getByRole('button', { name: 'Открыть в маршруте' }).click();
  await expect(page.locator('.nano')).toBeHidden();
  await expect(page.locator('#sheet')).toContainText('Каскелен');
  await expect(page).toHaveURL(/43\.87/);
});

test('what does not fit in the day is put off, and what has no road is named', async ({ page }) => {
  await open(page, { kmh: 30, alone: TOWNS.Каскелен! });
  await ask(page, 'объедь Алматы, Талгар, Каскелен, Конаев и Неведомск завтра с 9 до 11, по 30 минут');
  await expect(card(page).getByRole('heading')).toContainText('За день влезает 2 из 3');
  await expect(card(page)).toContainText('Отложить: Конаев');
  await expect(card(page)).toContainText('Нет дороги ближе 5 км, поэтому не в плане: Каскелен');
  await expect(card(page)).toContainText('Не нашёл на карте: Неведомск');
  await expect(page.locator('.pin--pin')).toHaveCount(2);
  // Another question takes the way off the map.
  await page.locator('#nano-input').fill('объедь мои места');
  await page.locator('#nano-input').press('Enter');
  await expect(card(page)).toContainText('Сохранённых мест мало');
  await expect(page.locator('.pin--pin')).toHaveCount(0);
});

test('a search that had no time is asked again, and is not told as nothing found', async ({ page }) => {
  await open(page, { crowded: 'Талгар' });
  await ask(page, 'объедь Алматы, Талгар, Каскелен, Конаев и Неведомск за день');
  await expect(card(page).getByRole('heading')).toContainText('Объезд 4 точек');
  await expect(card(page)).not.toContainText('Талгар-1');
  await expect(card(page)).toContainText('Неведомск (поиск не успел ответить, спросите ещё раз)');
});

test('rows of a table: only the coordinates leave the page', async ({ page }) => {
  const sent = await open(page);
  await ask(page, 'объедь эти 8 точек за день');
  await expect(card(page)).toContainText('Какие места объехать?');
  await page.locator('.nano__line input[type=file]').setInputFiles(PLACES);
  await expect(page.getByRole('region', { name: 'Свой файл на карте' })).toContainText('на карте 24');
  await ask(page, 'объедь филиалы в Алматы за день');
  await expect(card(page).getByRole('heading')).toContainText('Объезд 4 точек');
  await expect(card(page)).toContainText('отправлены только координаты');
  await ask(page, 'объедь все точки за день, по 5 минут');
  await expect(card(page).getByRole('heading')).toContainText('из 24');
  expect(sent.filter((x) => /Сункар|илиал/.test(x.body))).toEqual([]);
  expect(sent.filter((x) => x.url.includes('/assistant/'))).toEqual([]);
});

for (const theme of THEMES)
  test(`looks well: ${theme}`, async ({ page }) => {
    test.setTimeout(240_000);
    await page.emulateMedia({ colorScheme: theme });
    for (const [width, height] of [[412, 860], [1280, 720]] as const) {
      await page.setViewportSize({ width, height });
      await open(page);
      await ask(page, 'Объедь Алматы, Конаев, Талгар и Каскелен, выезд в 9:00, по 20 минут на точку');
      await page.waitForTimeout(2500);
      if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/raw-${width}-${theme}.png` });
      await look(page, `day-${width}`);
      await page.reload();
    }
  });
