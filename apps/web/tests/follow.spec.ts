/* Following a route with a receiver of our own: real routes of the server, invented movement. */
import { expect, type Page, test } from '@playwright/test';
import { look, SIZES, THEMES } from './look';

type P = [number, number];
interface Shape { routes: { geometry: P[]; duration: number }[] }
const VIA = '#at=43.2389,76.9455,14&p=route&via=43.2380,76.9450;43.2500,76.9400;43.2600,76.9280';
const sheet = (p: Page) => p.locator('#sheet');

/** Replaces the receiver before the page starts. */
async function receiver(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    let ok: ((p: unknown) => void) | null = null;
    let bad: ((e: unknown) => void) | null = null;
    w.watching = false;
    w.fix = (lon: number, lat: number, heading: number | null, o = {}) => ok?.({ timestamp: Date.now(), coords: { longitude: lon, latitude: lat, heading, speed: heading === null ? 0 : 10, accuracy: 6, ...o } });
    w.fail = (code: number) => bad?.({ code, PERMISSION_DENIED: 1, POSITION_UNAVAILABLE: 2, TIMEOUT: 3 });
    Object.defineProperty(navigator, 'geolocation', {
      value: {
        getCurrentPosition() {},
        watchPosition(a: typeof ok, b: typeof bad) {
          [ok, bad, w.watching] = [a, b, true];
          return 1;
        },
        clearWatch: () => ([ok, bad, w.watching] = [null, null, false]),
      },
    });
  });
}
const fix = (page: Page, [lon, lat]: P, heading: number | null, o = {}) =>
  page.evaluate(([a, b, h, x]) => (window as unknown as { fix(...v: unknown[]): void }).fix(a, b, h, x), [lon, lat, heading, o] as const);
const heading = (a: P, b: P) => ((Math.atan2((b[0] - a[0]) * Math.cos((a[1] * Math.PI) / 180), b[1] - a[1]) * 180) / Math.PI + 360) % 360;
const centre = (page: Page) => page.evaluate(() => document.querySelector('.position')!.textContent);
/** The map came to the latitude of the point. The panel moves the middle aside, so not the longitude;
 *  at zoom 14 the text has three digits or five. */
const arrived = (page: Page, [, lat]: P) =>
  expect.poll(async () => Math.abs(Number(/\d+\.\d+/.exec((await centre(page))!)![0]) - lat)).toBeLessThan(0.00051);

/** Opens the trip and sets off; returns the line and the requests for routes made after that. */
async function depart(page: Page, hash = VIA, button = 'Поехали') {
  await receiver(page);
  let shape!: Shape;
  const asked: { points: P[]; depart_bearing?: number; vehicle?: object; profile: string }[] = [];
  let going = false;
  page.on('request', (r) => going && r.url().includes('/api/v1/route?') && asked.push(r.postDataJSON()));
  page.on('response', async (r) => {
    if (!going && r.url().includes('/api/v1/route?') && r.ok()) shape = await r.json();
  });
  await page.goto(`/${hash}`);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await expect(sheet(page).getByRole('button', { name: button })).toBeEnabled();
  await expect.poll(() => !!shape).toBe(true);
  going = true;
  await sheet(page).getByRole('button', { name: button }).click();
  return { line: shape.routes[0]!.geometry, asked };
}

test('the way, a look aside, leaving the route, arrival', async ({ page }) => {
  const { line, asked } = await depart(page);
  await expect(sheet(page)).toContainText('Определяем местоположение');
  const k = 3;
  await fix(page, line[k]!, heading(line[k]!, line[k + 1]!));
  await expect(sheet(page).locator('.ahead strong')).toHaveText(/\d\s(м|км)$|Сейчас/);
  await expect(sheet(page)).toContainText('осталось');
  const before = await sheet(page).locator('.ahead p').first().innerText();
  expect(before.length).toBeGreaterThan(3);

  // The map goes along until it is moved by hand.
  const far = line[Math.floor(line.length / 3)]!;
  await fix(page, far, null);
  await arrived(page, far);
  await page.mouse.move(700, 400);
  await page.mouse.down();
  await page.mouse.move(800, 480, { steps: 5 });
  // Held before letting go: no throw.
  await page.waitForTimeout(500);
  await page.mouse.up();
  const back = sheet(page).getByRole('button', { name: 'Вернуть карту ко мне' });
  await expect(back).toBeVisible();
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/trip.png` });
  // The advice is in the middle of the sheet, the buttons at its bottom.
  const [whole, ahead, last] = await Promise.all([page.locator('.sheet__body'), sheet(page).locator('.ahead'), sheet(page).locator('.actions')].map(async (x) => (await x.boundingBox())!));
  expect(Math.abs(ahead!.y + ahead!.height / 2 - (whole!.y + (last!.y - whole!.y) / 2))).toBeLessThan(20);
  expect(whole!.y + whole!.height - last!.y - last!.height).toBeLessThan(24);
  await expect(sheet(page)).not.toContainText('Местоположение уходит');
  await page.waitForTimeout(2000);
  const still = await centre(page);
  await fix(page, line[Math.floor(line.length / 3) + 1]!, null);
  await page.waitForTimeout(1200);
  expect(await centre(page)).toBe(still);
  await back.click();
  await expect(back).toBeHidden();
  await arrived(page, line[Math.floor(line.length / 3) + 1]!);

  // Something else on the map does not end the trip.
  await page.keyboard.press('Escape');
  await expect(page.locator('.trip')).toContainText('мин');
  await page.locator('.trip').click();
  await expect(sheet(page).locator('.ahead')).toBeVisible();
  expect(asked).toEqual([]);

  // Half a kilometre aside: a new route from here with the goals that are left.
  const lost: P = [far[0] + 0.007, far[1]];
  await fix(page, lost, 90);
  await expect.poll(() => asked.length).toBe(1);
  expect(asked[0]!.points[0]).toEqual(lost);
  expect(asked[0]!.points.at(-1)).toEqual([76.928, 43.26]);
  expect(asked[0]!.depart_bearing).toBe(90);
  await expect(sheet(page)).not.toContainText('Вы ушли с маршрута');

  await fix(page, [76.928, 43.26], null);
  // The end of the line may lie beside the point, on the road.
  const end = line.at(-1)!;
  await fix(page, end, null);
  await expect(sheet(page).getByRole('heading', { name: 'Вы на месте' })).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { watching: boolean }).watching)).toBe(false);
  await sheet(page).getByRole('button', { name: 'Готово' }).click();
  await expect(sheet(page).getByRole('button', { name: 'Поехали' })).toBeVisible();
});

test('passed goals are not asked for again', async ({ page }) => {
  const { line, asked } = await depart(page);
  const late = line[Math.floor(line.length * 0.9)]!;
  await fix(page, late, null);
  await expect(sheet(page).locator('.ahead')).toBeVisible();
  await fix(page, [late[0] - 0.006, late[1]], 270);
  await expect.poll(() => asked.length).toBe(1);
  expect(asked[0]!.points).toHaveLength(2);
});

test('without the network the old route stays, attempts are spaced, the connection brings a new one', async ({ page }) => {
  const { line, asked } = await depart(page);
  const at = line[5]!;
  await fix(page, at, null);
  await expect(sheet(page).locator('.ahead')).toBeVisible();
  await page.route('**/api/v1/route?*', (r) => r.abort('internetdisconnected'));
  const lost: P = [at[0] + 0.006, at[1]];
  const from = Date.now();
  while (Date.now() - from < 6000) {
    await fix(page, lost, 90);
    await page.waitForTimeout(300);
  }
  expect(asked).toHaveLength(1);
  await expect(sheet(page)).toContainText('связи с сервером нет');
  await expect(sheet(page)).toContainText('На карте прежний маршрут');
  await page.unroute('**/api/v1/route?*');
  await fix(page, lost, 90);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(sheet(page)).not.toContainText('связи с сервером нет');
  expect(asked).toHaveLength(2);
});

test('honest about the receiver: rough, lost, silent, forbidden', async ({ page }) => {
  await page.clock.install();
  const { line, asked } = await depart(page);
  await fix(page, [line[0]![0] + 0.05, line[0]![1]], null, { accuracy: 3000 });
  await expect(sheet(page)).toContainText('с точностью 3 км');
  await expect(sheet(page).locator('.ahead')).toHaveCount(0);
  expect(asked, 'no route is asked from a guess').toEqual([]);
  await fix(page, line[2]!, null);
  await expect(sheet(page).locator('.ahead')).toBeVisible();
  await page.clock.fastForward(32_000);
  await expect(sheet(page)).toContainText('Показано последнее известное');
  await page.evaluate(() => (window as unknown as { fail(c: number): void }).fail(2));
  await expect(sheet(page)).toContainText('Сигнал потерян');
  await page.evaluate(() => (window as unknown as { fail(c: number): void }).fail(1));
  await expect(sheet(page)).toContainText('Доступ к местоположению запрещён');
  await sheet(page).getByRole('button', { name: 'Повторить' }).click();
  await fix(page, line[2]!, null);
  await expect(sheet(page).locator('.ahead')).toBeVisible();
  await sheet(page).getByRole('button', { name: 'Завершить' }).click();
  await expect(sheet(page).getByRole('button', { name: 'Поехали' })).toBeVisible();
});

test('over plain HTTP says why not', async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(window, 'isSecureContext', { value: false }));
  await page.goto(`/${VIA}&by=foot`);
  await expect(sheet(page).getByRole('button', { name: 'Идти' })).toBeDisabled();
  await expect(sheet(page)).toContainText('только по HTTPS или на localhost');
});

test('a browser that really refuses', async ({ page }) => {
  await page.goto(`/${VIA}`);
  await sheet(page).getByRole('button', { name: 'Поехали' }).click();
  await expect(sheet(page)).toContainText('Доступ к местоположению запрещён');
});

for (const theme of THEMES)
  for (const [width, height] of SIZES)
    test(`look: ${theme}, ${width} px`, async ({ browser }) => {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width, height }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      const { line } = await depart(page);
      const at = line[Math.floor(line.length / 3)]!;
      await fix(page, at, null);
      await expect(sheet(page).locator('.ahead')).toBeVisible();
      await page.waitForTimeout(2500);
      await look(page, 'follow');
      await page.route('**/api/v1/route?*', (r) => r.abort());
      await fix(page, [at[0] + 0.004, at[1]], 90);
      await expect(sheet(page)).toContainText('связи с сервером нет');
      await page.waitForTimeout(1500);
      await look(page, 'follow-off');
      await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
      await look(page, 'follow-closed');
      await context.close();
    });
