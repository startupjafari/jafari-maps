/* What only the real engine can show: hits on drawn things, dragged markers, long press. */
import { expect, type Page, test } from '@playwright/test';

const sheet = (p: Page) => p.locator('#sheet');
const hash = (p: Page) => new URLSearchParams(new URL(p.url()).hash.slice(1));

async function ready(page: Page, h: string) {
  await page.goto(`/${h}`);
  await expect(page.locator('#map canvas')).toBeVisible();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}
const middle = async (page: Page) => {
  const r = (await page.locator('#map').boundingBox())!;
  return [r.x + r.width / 2, r.y + r.height / 2] as const;
};

test('a click on a drawn place opens its card', async ({ page, request }) => {
  // A big public building is certainly labelled; its place comes from the search. The search refuses
  // while it is overloaded or was asked too often from this address, and the click is what is tested here.
  let hit: { position: [number, number] } | undefined;
  await expect(async () => {
    const res = await request.get('/api/v1/search?q=%D0%90%D0%BA%D0%B8%D0%BC%D0%B0%D1%82%20%D0%B3%D0%BE%D1%80%D0%BE%D0%B4%D0%B0%20%D0%90%D0%BB%D0%BC%D0%B0%D1%82%D1%8B&lang=ru&lat=43.238&lon=76.945&limit=1');
    expect(res.status(), await res.text()).toBe(200);
    [hit] = (await res.json()).hits;
  }).toPass({ intervals: [2000], timeout: 30_000 });
  await ready(page, `#at=${hit!.position[1]},${hit!.position[0]},17`);
  await page.mouse.click(...(await middle(page)));
  await expect(sheet(page).getByRole('button', { name: 'В избранное' })).toBeVisible();
  expect(hash(page).get('o')).toMatch(/^[nwr]\d+$/);
});

test('a dragged route point changes the route', async ({ page }) => {
  await ready(page, '#at=43.249,76.9365,14&p=route&via=43.2380,76.9450;43.2600,76.9280');
  await expect(page.locator('.pin--pin')).toHaveCount(2);
  await expect(sheet(page).locator('.steps .row').first()).toBeVisible();
  await page.waitForTimeout(2500);
  const pin = (await page.locator('.pin--pin').first().boundingBox())!;
  const [x, y] = [pin.x + pin.width / 2, pin.y + pin.height / 2];
  const before = hash(page).get('via')!.split(';');
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 40, y - 40, { steps: 5 });
  await page.mouse.up();
  await expect.poll(() => hash(page).get('via')!.split(';')[0]).not.toBe(before[0]);
  expect(hash(page).get('via')!.split(';')[1]).toBe(before[1]);
});

test('keyboard focus brings a marker into view and moves no other', async ({ page }) => {
  await ready(page, '#at=43.26,76.9455,15&here=43.2100,76.9580');
  await page.waitForTimeout(1500);
  // Opening the link has shown the marker: move away from it first.
  await page.evaluate(() => (location.hash = 'at=43.26,76.9455,15&p=here&here=43.2100,76.9580'));
  await page.waitForTimeout(2500);
  const pin = page.locator('.pin--pin');
  await page.locator('#map [tabindex]').first().focus();
  await page.keyboard.press('Tab');
  await expect(pin).toBeFocused();
  await expect.poll(() => pin.evaluate((e) => e.parentElement!.parentElement!.scrollTop)).toBe(0);
  await expect(pin).toBeInViewport();
});

test('the map is a globe and is tilted by hand', async ({ page }) => {
  await ready(page, '#at=48,67,2&p=about');
  for (const gone of ['Глобус', 'Плоская', 'Под углом', 'Сейчас']) await expect(sheet(page).getByRole('radio', { name: gone })).toHaveCount(0);
  const box = (await page.locator('#map').boundingBox())!;
  const [x, y] = [box.x + box.width - 200, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down({ button: 'right' });
  await page.mouse.move(x, y - 120, { steps: 6 });
  await page.mouse.up({ button: 'right' });
  // The fifth number of the address is the tilt.
  await expect(page).toHaveURL(/#at=[^&]*,[^&]*,[^&]*,[^&]*,[1-9]/);
});

test.describe('touch', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test('a long press asks what is here, a pan does not', async ({ page }) => {
    await ready(page, '#at=43.2389,76.9455,15');
    const cdp = await page.context().newCDPSession(page);
    const touch = (type: string, points: { x: number; y: number }[]) => cdp.send('Input.dispatchTouchEvent', { type: type as 'touchStart', touchPoints: points });
    const at = hash(page).get('at');
    await touch('touchStart', [{ x: 200, y: 500 }]);
    for (let i = 1; i <= 6; i++) await touch('touchMove', [{ x: 200 - i * 12, y: 500 - i * 12 }]);
    await page.waitForTimeout(900);
    await touch('touchEnd', []);
    await expect.poll(() => hash(page).get('at')).not.toBe(at);
    await expect(sheet(page)).toBeHidden();
    await touch('touchStart', [{ x: 200, y: 300 }]);
    await page.waitForTimeout(900);
    await touch('touchEnd', []);
    await expect(sheet(page).getByRole('button', { name: 'Отсюда' })).toBeVisible();
  });
});
