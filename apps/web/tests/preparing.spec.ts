/* What a reader sees while the server is still preparing its data: 503 `preparing`, docs/API.md. */
import { expect, type Page, type Route, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const AT = '#at=43.2389,76.9455,14';
const sheet = (p: Page) => p.locator('#sheet');
const title = (p: Page) => sheet(p).getByText('Сервер готовит данные').last();
const button = (p: Page) => sheet(p).getByRole('button', { name: 'Повторить' });
const waits = (p: Page) => sheet(p).getByText('Карта повторит запрос сама');

const no = (r: Route, code = 'preparing', status = 503, after?: number) =>
  r.fulfill({ status, headers: after ? { 'retry-after': String(after) } : {}, json: { error: { code, message: '' } } });
const card = (id: string) => ({
  id, dataset: 'kz', class: 'government', name: `Здание ${id}`, names: {}, position: [76.9457, 43.2363], bbox: null, address: null, attrs: {},
});

/** Counts the requests for cards; `answer` gets how many there were before of the same object. */
async function open(page: Page, answer: (r: Route, id: string, before: number) => Promise<void>, hash = `${AT}&p=object&o=n1`) {
  const asked: string[] = [];
  await page.route('**/*.wasm', (r) => r.abort());
  await page.route(/\/api\/v1\/features\//, (r) => {
    const id = new URL(r.request().url()).pathname.split('/').at(-1)!;
    const before = asked.filter((x) => x === id).length;
    asked.push(id);
    return answer(r, id, before);
  });
  await page.goto(`/${hash}`);
  return asked;
}

test('a card opens by itself once the server is ready', async ({ page }) => {
  const asked = await open(page, (r, id, before) => (before < 2 ? no(r, 'preparing', 503, 3) : r.fulfill({ json: card(id) })));
  await expect(title(page)).toBeVisible();
  await expect(waits(page)).toBeVisible();
  await expect(button(page)).toBeVisible();
  const start = Date.now();
  await expect(sheet(page).getByRole('heading', { name: 'Здание n1' })).toBeVisible();
  // Twice the three seconds the server asked for, less the time the page took to be looked at.
  expect(Date.now() - start).toBeGreaterThan(4500);
  expect(asked).toEqual(['n1', 'n1', 'n1']);
});

test('the tries end, and the button remains', async ({ page }) => {
  await page.clock.install();
  const asked = await open(page, (r) => no(r));
  await expect(waits(page)).toBeVisible();
  // The first pauses are so short that they also pass by themselves between the steps.
  await expect.poll(async () => (await page.clock.runFor(61_000), asked.length), { timeout: 20_000 }).toBe(9);
  await expect(waits(page)).toHaveCount(0);
  await expect(title(page)).toBeVisible();
  await page.clock.runFor(600_000);
  expect(asked).toHaveLength(9);
  await button(page).click();
  await expect.poll(() => asked.length).toBe(10);
  await expect(waits(page)).toBeVisible();
});

test('nothing is asked for after the card is closed or another one is opened', async ({ page }) => {
  await page.clock.install();
  const asked = await open(page, (r, id) => (id === 'n1' ? no(r) : r.fulfill({ json: card(id) })));
  await expect(waits(page)).toBeVisible();
  await page.evaluate((h) => (location.hash = h), `${AT}&p=object&o=n2`);
  await expect(sheet(page).getByRole('heading', { name: 'Здание n2' })).toBeVisible();
  await page.clock.runFor(300_000);
  expect(asked).toEqual(['n1', 'n2']);
  await page.evaluate((h) => (location.hash = h), `${AT}&p=object&o=n1`);
  await expect(waits(page)).toBeVisible();
  await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
  await expect(sheet(page)).toHaveCount(0);
  await page.clock.runFor(300_000);
  expect(asked).toEqual(['n1', 'n2', 'n1']);
});

// A limit that ends in seconds is waited for in silence (lib/retry.ts); this one is longer.
for (const [code, status, after] of [['rate_limited', 429, 60], ['overloaded', 503, 1], ['timeout', 503, 1]] as const)
  test(`a server that answers ${code} is not asked again without a press`, async ({ page }) => {
    await page.clock.install();
    const asked = await open(page, (r) => no(r, code, status, after));
    await expect(button(page)).toBeVisible();
    await expect(waits(page)).toHaveCount(0);
    await page.clock.runFor(300_000);
    expect(asked).toHaveLength(1);
  });

for (const [locale, words] of [['kk-KZ', 'Карта сұрауды өзі қайталайды'], ['en-GB', 'The map will ask again by itself']] as const)
  test.describe(locale, () => {
    test.use({ locale });
    test('the wait is told in the language of the reader', async ({ page }) => {
      await open(page, (r) => no(r, 'preparing', 503, 60));
      await expect(sheet(page).getByText(words)).toBeVisible();
    });
  });

test('the wait looks right on a phone and on a wide screen, light and dark', async ({ page }) => {
  await open(page, (r) => no(r, 'preparing', 503, 200));
  for (const colorScheme of THEMES)
    for (const [width, height] of [...SIZES, [1440, 900] as const]) {
      await page.emulateMedia({ colorScheme });
      await page.setViewportSize({ width, height });
      await expect(waits(page)).toBeVisible();
      await look(page, 'preparing');
    }
});

test('objects of layers come by themselves too, and not for ever', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  let [asked, ready] = [0, false];
  await page.route(/\/api\/v1\/catalog\/objects\?/, (r) => {
    asked += 1;
    return ready ? r.fallback() : no(r);
  });
  await page.goto(`/${AT}&p=layers&l=quakes`);
  await expect(page.locator('#map canvas')).toBeVisible();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await sheet(page).getByRole('button', { name: /Землетрясения/ }).last().click();
  await expect(title(page)).toBeVisible();
  await page.clock.install();
  // What was set before the clock is over in real time; a press begins a row of tries under the clock.
  await button(page).click();
  const from = asked;
  for (let i = 0; i < 9; i++) {
    await page.clock.runFor(61_000);
    await page.waitForTimeout(150);
  }
  const all = asked;
  expect(all - from).toBeGreaterThanOrEqual(7);
  expect(all - from).toBeLessThanOrEqual(10);
  await page.clock.runFor(600_000);
  await page.waitForTimeout(300);
  expect(asked).toBe(all);
  ready = true;
  await button(page).click();
  await expect(sheet(page).getByRole('button', { name: /Сильный толчок/ })).toBeVisible();
});
