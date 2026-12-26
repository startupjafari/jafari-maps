/* Stories of countries and themes, a history of events, and a show as a video. */
import { readFile } from 'node:fs/promises';
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

const line = (p: Page) => p.locator('#nano-input');
const nano = (p: Page) => p.locator('.nano');
const words = (p: Page) => p.locator('.nano__say');

async function visit(page: Page, o: { still?: boolean; events?: number } = {}) {
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/(plan|answer)$/, (r) => r.fulfill({ json: r.request().url().endsWith('plan') ? { plan: null, ms: 900 } : { answer: null, ms: 0 } }));
  if (o.events !== undefined) await feed(page, o.events);
  if (o.still !== false) await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/#at=48,67,3');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
}
const ask = async (page: Page, text: string) => {
  await line(page).fill(text);
  await line(page).press('Enter');
};
const phase = (page: Page, is: string, ms = 90_000) => expect(nano(page)).toHaveAttribute('data-phase', is, { timeout: ms });

/** So many quakes over ten days, the newest first, in pages. */
async function feed(page: Page, n: number) {
  const now = Date.now();
  const all = Array.from({ length: n }, (_, i) => {
    const at = new Date(now - ((i + 1) / n) * 10 * 86_400_000).toISOString();
    return { id: `usgs-earthquakes/${i}`, source: 'usgs-earthquakes', object: `${i}`, kind: 'earthquake', severity: 'info', value: 3 + (i % 40) / 10, names: { en: `Place ${i}` }, position: [((i * 37) % 340) - 170, ((i * 13) % 120) - 60], at, observed_at: at, status: 'current' };
  });
  await page.route(/\/api\/v1\/events\?/, async (r) => {
    const q = new URL(r.request().url()).searchParams;
    const from = Number(q.get('after') ?? 0);
    const size = Number(q.get('limit') ?? 50);
    // The planet is asked for in parts.
    const box = q.get('bbox')?.split(',').map(Number);
    const some = box ? all.filter((e) => e.position[0]! >= box[0]! && e.position[0]! < box[2]!) : all;
    const real = await (await r.fetch({ url: r.request().url().replace(/limit=\d+/, 'limit=1').replace(/&after=[^&]*/, '') })).json();
    await r.fulfill({ json: { ...real, now: new Date(now).toISOString(), events: some.slice(from, from + size), next: from + size < some.length ? String(from + size) : null } });
  });
}

test('a story of a country: chapters with words and numbers of the data', async ({ page }) => {
  await visit(page);
  await ask(page, 'сделай презентацию о Казахстане');
  await phase(page, 'show');
  await expect(page.locator('.nano__steps li')).not.toHaveCount(1);
  const n = await page.locator('.nano__steps li').count();
  expect(n).toBeGreaterThanOrEqual(5);
  expect(n).toBeLessThanOrEqual(8);
  await expect(nano(page).getByRole('heading', { name: 'Казахстан' })).toBeVisible();
  await expect(words(page)).toContainText(/\d/);
  await expect(page.locator('.nano__source')).toContainText(/Данные/);
  await expect(nano(page).getByRole('heading', { name: 'Астана' })).toBeVisible({ timeout: 30_000 });
  await phase(page, 'done');
  await expect(nano(page).getByRole('button', { name: 'Сохранить видео' })).toBeVisible();
});

test('pause, next and stop', async ({ page }) => {
  await visit(page, { still: false });
  await ask(page, 'расскажи о вулканах мира');
  await phase(page, 'show');
  await page.getByRole('button', { name: 'Дальше' }).click();
  await expect(nano(page).locator('.nano__title .jm-num')).toContainText('2', { timeout: 10_000 });
  await page.getByRole('button', { name: 'Пауза' }).click();
  // The address is written when the camera rests; on a slow computer it is late.
  let at = '';
  await expect.poll(async () => at === (at = await page.evaluate(() => location.hash)), { intervals: [1500], timeout: 15_000 }).toBe(true);
  await page.getByRole('button', { name: 'Продолжить' }).click();
  await page.getByRole('button', { name: 'Остановить' }).click();
  await phase(page, 'done');
});

test('a history says how many days there really are, and its time can be moved', async ({ page }) => {
  await visit(page, { events: 700 });
  await ask(page, 'покажи землетрясения за месяц');
  const card = page.locator('.nano__answer');
  await expect(card.getByRole('heading')).toHaveText('Землетрясения за 10 дней', { timeout: 60_000 });
  await expect(card).toContainText('а не 30');
  // Who wants no motion sees all of them at once.
  await expect(page.locator('.history__now strong').first()).toHaveText('700');
  const time = page.getByRole('slider', { name: 'Время' });
  await time.fill('500');
  await expect(page.locator('.history__now strong').first()).toHaveText(/^3[45]\d$/);
  await page.getByRole('button', { name: '×4' }).click();
  await page.getByRole('button', { name: 'Показать по порядку' }).click();
  await expect(page.locator('.history__now strong').first()).toHaveText('700', { timeout: 20_000 });
  await expect(page.getByRole('button', { name: 'С начала' })).toBeVisible();
});

test('a show as a video', async ({ page }) => {
  test.setTimeout(300_000);
  // Half the picture: here it is drawn without a video card.
  await page.addInitScript(() => Object.defineProperty(navigator, 'deviceMemory', { value: 2 }));
  await visit(page);
  await ask(page, 'лети в Астану');
  await phase(page, 'done');
  await ask(page, 'сохрани видео');
  await page.getByRole('button', { name: 'Горизонтальное 16:9' }).click();
  await expect(page.locator('.film progress')).toBeVisible({ timeout: 20_000 });
  const save = page.locator('.film a[download]');
  await expect(save).toBeVisible({ timeout: 260_000 });
  // Played on an empty page: the application itself is not allowed to play anything.
  const [file] = await Promise.all([page.waitForEvent('download'), save.click()]);
  const bytes = (await readFile(await file.path())).toString('base64');
  const type = file.suggestedFilename().endsWith('.mp4') ? 'video/mp4' : 'video/webm';
  const player = await page.context().newPage();
  const film = await player.evaluate(async (src) => {
    const v = document.createElement('video');
    v.src = src;
    await new Promise((ok, no) => ((v.onloadedmetadata = ok), (v.onerror = () => no(new Error(v.error?.message)))));
    return [v.videoWidth, v.videoHeight, v.duration];
  }, `data:${type};base64,${bytes}`);
  await player.close();
  expect(film.slice(0, 2)).toEqual([1280, 720]);
  expect(film[2]).toBeGreaterThan(5);
  await page.locator('.film').getByRole('button', { name: 'Закрыть' }).click();
  await expect(page.locator('.film')).toHaveCount(0);
});

for (const [w, h] of [[1280, 720], [412, 860]] as const)
  for (const theme of THEMES)
    test(`looks: ${w} ${theme}`, async ({ page }) => {
      await page.setViewportSize({ width: w, height: h });
      await page.emulateMedia({ colorScheme: theme });
      await visit(page, { events: 700 });
      await ask(page, 'расскажи о Японии');
      await expect(words(page)).toBeVisible({ timeout: 90_000 });
      await look(page, `story-${w}-${theme}`);
      await phase(page, 'done');
      await nano(page).getByRole('button', { name: 'Сохранить видео' }).click();
      await look(page, `film-${w}-${theme}`);
      await page.locator('.film').getByRole('button', { name: 'Закрыть' }).click();
      await ask(page, 'покажи землетрясения за месяц');
      await expect(page.locator('.history')).toBeVisible({ timeout: 60_000 });
      await look(page, `history-${w}-${theme}`);
    });
