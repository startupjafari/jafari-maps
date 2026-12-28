/* The elevation profile of a measured line. Needs a running server whose dataset has terrain around Almaty. */
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

/** Between the city and the mountains, on the measuring sheet. */
const HERE = '#at=43.1900,76.9900,12&p=measure';
const sheet = (p: Page) => p.locator('#sheet');
const chart = (p: Page) => sheet(p).getByRole('slider', { name: 'Профиль высот' });
const now = (p: Page) => sheet(p).locator('.profile__now');
const mark = (p: Page) => p.locator('.pin--track');
const metres = (s: string) => Number(s.replace(/[^\d−-]/g, '').replace('−', '-'));
type Heights = (number | null)[];

test.beforeEach(async ({ request }) => {
  const d = ((await (await request.get('/api/v1/datasets')).json()) as { id: string; terrain?: unknown }[]).find((x) => x.terrain && x.id !== 'moon');
  test.skip(!d?.terrain, 'the dataset has no terrain');
});
async function ready(page: Page) {
  await page.goto(`/${HERE}`);
  // The notice is not there yet either while the page itself is still loading.
  await expect(page.locator('#map canvas').first()).toBeAttached();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}
/** Three presses on the free part of the map; returns them. */
async function draw(page: Page) {
  const { width, height } = page.viewportSize()!;
  const phone = width < 720;
  // Clear of the sheet, which is on the left or, on a phone, below.
  const at = (phone ? [[0.2, 0.17], [0.5, 0.3], [0.75, 0.22]] : [[0.6, 0.3], [0.7, 0.55], [0.85, 0.7]]).map(([x, y]) => [x! * width, y! * height] as const);
  for (const [i, [x, y]] of at.entries()) {
    await page.mouse.click(x, y);
    await expect(page.locator('.pin--vertex')).toHaveCount(i + 1);
    // Two presses in a row would be a double one.
    await page.waitForTimeout(400);
  }
  return at;
}
/** The answers of the server about heights, changed on the way. */
const heights = (page: Page, change: (h: Heights) => Heights) =>
  page.route('**/api/v1/elevation?*', async (r) => {
    const body = await (await r.fetch()).json();
    await r.fulfill({ json: { heights: change(body.heights) } });
  });

test('a measured line has its profile, and the chart and the map point at each other', async ({ page }) => {
  await ready(page);
  await expect(chart(page)).toHaveCount(0);
  const at = await draw(page);
  await expect(chart(page)).toBeVisible();
  const facts = await sheet(page).locator('.climb dt').allTextContents();
  expect(facts).toEqual(['Набор', 'Спуск', 'Макс. уклон', 'Минимум', 'Максимум']);
  const [up, down, , low, high] = (await sheet(page).locator('.climb dd').allTextContents()).map(metres) as [number, number, number, number, number];
  expect(low).toBeGreaterThan(700);
  expect(high - low).toBeGreaterThan(100);
  expect(Math.max(up, down)).toBeGreaterThan(100);
  await expect(sheet(page).locator('.climb dd').nth(2)).toHaveText(/^\d+(,\d)?\s%$/);
  await expect(chart(page)).toHaveAccessibleDescription(/Макс\. уклон: .+\s%/);

  // From the chart to the map.
  await chart(page).scrollIntoViewIfNeeded();
  const box = (await chart(page).boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + 50);
  await expect(now(page)).toHaveText(/^[\d\s]+\sм, [\d,]+\sк?м от начала$/);
  await expect(mark(page)).toHaveCount(1);

  // From the map to the chart: the mark is on the line, right under the mouse.
  const [a, b] = [at[0]!, at[1]!];
  const half = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2] as const;
  await page.mouse.move(half[0] + 3, half[1] - 3);
  await expect(now(page)).toContainText('от начала');
  await expect(sheet(page).locator('.profile__cross')).toHaveCount(1);
  await expect
    .poll(async () => {
      const m = await mark(page).boundingBox();
      return m ? Math.hypot(m.x + m.width / 2 - half[0], m.y + m.height / 2 - half[1]) : 999;
    })
    .toBeLessThan(12);
  const way = async () => Number(await chart(page).getAttribute('aria-valuenow'));
  const first = await way();
  await page.mouse.move((at[1]![0] + at[2]![0]) / 2, (at[1]![1] + at[2]![1]) / 2);
  await expect.poll(way).toBeGreaterThan(first);
  await page.mouse.move(half[0] + 120, half[1] - 120);
  await expect(mark(page)).toHaveCount(0);

  // What the keyboard picked is not put away by a mouse that passes by.
  await page.keyboard.press('Tab');
  await chart(page).focus();
  await page.keyboard.press('End');
  await expect(mark(page)).toHaveCount(1);
  await page.mouse.move(half[0] + 140, half[1] - 140);
  await expect(mark(page)).toHaveCount(1);

  // An area has no way along it.
  await sheet(page).getByRole('radio', { name: 'Площадь' }).click();
  await expect(chart(page)).toHaveCount(0);
});

test('a map without heights says so and does not ask for them', async ({ page }) => {
  await page.route('**/api/v1/datasets', async (r) => {
    const list = await (await r.fetch()).json();
    for (const d of list) d.terrain = null;
    await r.fulfill({ json: list });
  });
  let asked = 0;
  page.on('request', (r) => void (asked += Number(r.url().includes('/elevation'))));
  await ready(page);
  await expect(sheet(page)).not.toContainText('нет высот');
  await draw(page);
  await expect(sheet(page)).toContainText('В этой карте нет высот');
  await expect(sheet(page).locator('.climb, .profile')).toHaveCount(0);
  expect(asked).toBe(0);
});

test('unknown heights are gaps and never zeros', async ({ page }) => {
  let change = (h: Heights): Heights => h.map((v, i) => (i > h.length / 3 && i < h.length / 2 ? null : v));
  await heights(page, (h) => change(h));
  await ready(page);
  await draw(page);
  await expect(sheet(page).locator('.profile__line')).toHaveCount(2);
  await expect(sheet(page)).toContainText('На части пути высота неизвестна');
  expect(metres(await sheet(page).locator('.climb dd').nth(3).innerText())).toBeGreaterThan(700);
  change = (h) => h.map(() => null);
  await sheet(page).getByRole('button', { name: 'Отменить точку' }).click();
  await expect(sheet(page)).toContainText('Высоты вдоль этой линии неизвестны');
  await expect(sheet(page).locator('.climb, .profile')).toHaveCount(0);
});

test('a failure can be repeated', async ({ page }) => {
  let broken = true;
  await page.route('**/api/v1/elevation?*', (r) => (broken ? r.fulfill({ status: 503, json: { error: { code: 'overloaded', message: 'busy' } } }) : r.continue()));
  await ready(page);
  await draw(page);
  const again = sheet(page).getByRole('button', { name: 'Повторить' });
  await expect(again).toBeVisible();
  broken = false;
  await again.click();
  await expect(chart(page)).toBeVisible();
});

for (const [width, height] of [[390, 844], [820, 1180], [1440, 900]] as const)
  for (const theme of THEMES)
    test.describe(`${width} ${theme}`, () => {
      test.use({ viewport: { width, height }, colorScheme: theme });
      test('looks right', async ({ page }) => {
        await ready(page);
        await draw(page);
        await chart(page).scrollIntoViewIfNeeded();
        const box = (await chart(page).boundingBox())!;
        await page.mouse.move(box.x + box.width * 0.6, box.y + 50);
        await expect(mark(page)).toHaveCount(1);
        await look(page, 'profile');
      });
    });
