/* Satellites and aircraft over the map: the switches in the column of looks, the plates, the cards, and what is said when there is
 * nothing. The answers are made here; the orbits are real ones of a day, moved to now. */
import { expect, type Page, test } from '@playwright/test';
import { look, SIZES, THEMES } from './look';

const source = (id: string, attribution: string, license: string) => ({ id, names: { ru: attribution }, license, attribution, url: 'https://example.org/', notice: '' });
const plate = (p: Page, name: string) => p.getByRole('region', { name, exact: true });
const sheet = (p: Page) => p.locator('#sheet');

async function open(page: Page, hash: string, o: { satellites?: [number, object]; aircraft?: object | null } = {}) {
  const now = Date.now() / 1000;
  const asked = { satellites: 0, aircraft: [] as URLSearchParams[] };
  await page.route(/\/api\/v1\/live\/satellites$/, (r) => {
    asked.satellites++;
    const [status, json] = o.satellites ?? [200, {
      fetched: new Date().toISOString(), fresh_for: 172800, source: source('celestrak-satellites', 'CelesTrak', 'LicenseRef-CelesTrak'),
      kinds: ['other', 'station', 'navigation', 'weather', 'internet'], names: ['ISS (ZARYA)', 'KAZSAT-3', 'STARLINK-1'], kind: [1, 0, 4], owners: ['ISS', 'KAZ', 'US'], owner: [0, 1, 2],
      orbits: [[25544, now, 15.49, 0.0005, 51.63, 247.4, 130.5, 325, 0.00015], [39728, now, 1.0027, 0.0002, 0.02, 90, 100, 200, 0], [44713, now, 15.06, 0.0001, 53, 100, 90, 270, 0.0001]],
    }];
    return r.fulfill({ status, json });
  });
  await page.route(/\/api\/v1\/live\/satellites\/\d+$/, (r) =>
    r.fulfill({ json: { id: 25544, name: 'ISS (ZARYA)', kind: 'station', designator: '1998-067A', epoch: new Date().toISOString(), period: 92.9, inclination: 51.63, object: 'PAY', status: '+', owner: 'ISS', launched: '1998-11-20', site: 'TYMSC', apogee: 421, perigee_height: 413, radar: null } }));
  await page.route(/\/api\/v1\/live\/aircraft(\?|$)/, (r) => {
    asked.aircraft.push(new URL(r.request().url()).searchParams);
    const one = { id: '3c6444', key: 0x3c6444, time: Date.now() / 1000, lon: 68.4, lat: 46.9, altitude: 10972.8, ground: false, speed: 230, course: 92, climb: 0, flight: 'DLH4AB', registration: 'D-AIBD', model: 'A319', description: 'AIRBUS A-319', operator: 'Lufthansa', category: 'A3', squawk: '1000', outside: -54, military: false };
    return r.fulfill({ json: { aircraft: [one], cells: 4, unknown: 0, next: 60, spent: false, source: source('adsb-lol-aircraft', 'adsb.lol', 'ODbL-1.0'), ...o.aircraft } });
  });
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return asked;
}

test('both are switched beside the looks of the map and stay in the address', async ({ page }) => {
  const asked = await open(page, '/#at=46.9,68.4,6');
  expect(asked.satellites + asked.aircraft.length).toBe(0);
  await page.locator('#mode-view').hover();
  await page.getByRole('switch', { name: 'Спутники' }).click();
  await page.getByRole('switch', { name: 'Самолёты' }).click();
  await expect(page).toHaveURL(/fly=satellites,aircraft/);
  await expect(plate(page, 'Спутники')).toContainText('3 спутника');
  await expect(plate(page, 'Самолёты')).toContainText('1 самолёт');
  // The column lies over the plates until the mouse leaves it.
  await page.mouse.move(600, 500);
  await expect(page.locator('#styles')).toBeHidden();
  await plate(page, 'Спутники').getByRole('button', { name: /Интернет/ }).click();
  await expect(plate(page, 'Спутники')).toContainText('1 спутник');
  await plate(page, 'Спутники').getByRole('button', { name: /Казахстан/ }).click();
  await expect(plate(page, 'Спутники')).toContainText('2 спутника');
  await plate(page, 'Спутники').getByRole('button', { name: 'Убрать спутники' }).click();
  await expect(plate(page, 'Спутники')).toBeHidden();
  await expect(page).not.toHaveURL(/satellites/);
});

test('a press on an aircraft opens its card', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,9&fly=aircraft');
  await expect(plate(page, 'Самолёты')).toContainText('1 самолёт');
  const box = (await page.locator('#map').boundingBox())!;
  const middle = [box.x + box.width / 2, box.y + box.height / 2] as const;
  // It is where it was heard, and higher than the ground it is over.
  await expect(async () => {
    for (const dy of [0, -10, -20, -30, 10]) {
      await page.mouse.click(middle[0] + 4, middle[1] + dy);
      if (await sheet(page).filter({ hasText: 'DLH4AB' }).isVisible()) return;
      await page.waitForTimeout(300);
    }
    await expect(sheet(page)).toContainText('DLH4AB', { timeout: 500 });
  }).toPass({ timeout: 45_000 });
  for (const text of ['AIRBUS A-319', 'Lufthansa', 'D-AIBD', '828 км/ч', '92°, восток', '−54 °C', 'adsb.lol']) await expect(sheet(page)).toContainText(text.replace(' км', '\u00a0км'));
  await expect(page).toHaveURL(/fo=aircraft\/3c6444/);
  await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
  await expect(page).toHaveURL(/fly=aircraft/);
  await expect(page).not.toHaveURL(/fo=/);
});

test('a link to a satellite shows where it is now and what is known of it', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,3&p=flyer&fo=satellite/25544');
  await expect(sheet(page)).toContainText('ISS (ZARYA)');
  for (const text of ['Космическая станция', 'Байконур, Казахстан', 'Работает', '1998-067A', '25544', 'CelesTrak']) await expect(sheet(page)).toContainText(text);
  const height = sheet(page).getByRole('group', { name: 'Сейчас' }).locator('strong').first();
  await expect(height).toHaveText(/^4\d\d\sкм$/, { timeout: 30_000 });
  const over = sheet(page).locator('.fact', { hasText: 'Находится над' });
  const before = await over.textContent();
  await expect(over).not.toHaveText(before!, { timeout: 15_000 });
});

test('why there is nothing is said in words', async ({ page }) => {
  const asked = await open(page, '/#at=46.9,68.4,6&fly=satellites,aircraft', { satellites: [409, { error: { code: 'disabled', message: 'x' } }], aircraft: { aircraft: [] } });
  await expect(plate(page, 'Спутники')).toContainText('Источник выключен');
  await expect(plate(page, 'Самолёты')).toContainText('Здесь нет приёмников');
  await plate(page, 'Самолёты').getByRole('button', { name: 'Показать Европу' }).click();
  await expect.poll(() => Number(asked.aircraft.at(-1)?.get('lat')), { timeout: 30_000 }).toBeCloseTo(50, 0);
  // The whole Earth is asked about without a place.
  await page.goto('/#at=46.9,68.4,1.5&fly=aircraft');
  await expect(plate(page, 'Самолёты')).toContainText('Издали видны самые частые модели', { timeout: 20_000 });
  await expect.poll(() => [...asked.aircraft.at(-1)!.keys()], { timeout: 20_000 }).toEqual([]);
});

for (const theme of THEMES)
  test(`plates and cards are readable, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
    await open(page, '/#at=46.9,68.4,6&fly=satellites,aircraft&p=flyer&fo=satellite/25544');
    await expect(sheet(page)).toContainText('Байконур', { timeout: 30_000 });
    for (const [width, height] of SIZES) {
      await page.setViewportSize({ width, height });
      await look(page, 'flyers');
    }
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.locator('#mode-view').hover();
    await expect(page.getByRole('switch', { name: 'Самолёты' })).toBeVisible();
    await look(page, 'flyers-column');
  });
