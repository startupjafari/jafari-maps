/* Ships over the map: the switch, the plate with the reason, the card, and that what flies is pressed as before. The answers are
 * made here. */
import { expect, type Page, test } from '@playwright/test';
import { look, SIZES, THEMES } from './look';

const source = (id: string, attribution: string, missing: string | null = null) => ({ id, names: { ru: attribution }, license: 'x', attribution, url: 'https://example.org/', notice: '', missing });
const HUB = source('aishub-ships', 'Data: AISHub contributors');
const plate = (p: Page) => p.getByRole('region', { name: 'Корабли', exact: true });
const sheet = (p: Page) => p.locator('#sheet');
const ship = (more: object = {}) => ({
  mmsi: 436000123, time: Date.now() / 1000, lon: 50.6, lat: 44.2, speed: 0, course: 40, heading: 45, status: 1, kind: 80, name: 'AKTAU STAR', callsign: 'UNXX', imo: 9468231, length: 150, width: 17, draught: 4.2, destination: 'BAKU', eta: null, ...more,
});

async function open(page: Page, hash: string, answer: object | [number, object] = {}) {
  const asked: URLSearchParams[] = [];
  await page.route(/\/api\/v1\/live\/ships(\?|$)/, (r) => {
    asked.push(new URL(r.request().url()).searchParams);
    if (Array.isArray(answer)) return r.fulfill({ status: answer[0], json: answer[1] });
    return r.fulfill({ json: { ships: [ship()], total: 1, next: 60, waiting: false, sources: [HUB], ...answer } });
  });
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return asked;
}
const refused = (code: string): [number, object] => [409, { error: { code, message: 'x' } }];

/** Presses around the middle until a card with the words is open. */
async function press(page: Page, words: string) {
  const box = (await page.locator('#map').boundingBox())!;
  await expect(async () => {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await expect(sheet(page)).toContainText(words, { timeout: 1500 });
  }).toPass({ timeout: 45_000 });
}

test('a ship is pressed and says what it is', async ({ page }) => {
  const asked = await open(page, '/#at=44.2,50.6,10');
  expect(asked).toHaveLength(0);
  await page.locator('#mode-view').hover();
  await page.getByRole('switch', { name: 'Корабли' }).click();
  await expect(page).toHaveURL(/fly=ships/);
  await expect(plate(page)).toContainText('1 корабль');
  await press(page, 'AKTAU STAR');
  for (const text of ['Танкер, Казахстан', 'На якоре', 'BAKU', '4,2\u00a0м', '150 × 17\u00a0м', '436000123', 'AISHub']) await expect(sheet(page)).toContainText(text);
  // At an anchor it has no course.
  await expect(sheet(page).getByRole('group', { name: 'Сейчас' })).toHaveText(/0\sкм\/ч.*Курс—/);
  await expect(page).toHaveURL(/fo=ship\/436000123/);
  await plate(page).getByRole('button', { name: 'Убрать корабли' }).click();
  await expect(sheet(page)).toBeHidden();
  await expect(page).not.toHaveURL(/fly|fo=/);
});

test('an aircraft over a ship is pressed first', async ({ page }) => {
  await page.route(/\/api\/v1\/live\/aircraft(\?|$)/, (r) =>
    r.fulfill({ json: { aircraft: [{ id: '3c6444', key: 0x3c6444, time: Date.now() / 1000, lon: 50.6, lat: 44.2, altitude: 0, ground: true, speed: 0, course: 92, climb: 0, flight: 'KZR123', military: false }], cells: 1, unknown: 0, next: 60, spent: false, source: source('adsb-lol-aircraft', 'adsb.lol') } }));
  await open(page, '/#at=44.2,50.6,10&fly=aircraft,ships');
  await expect(plate(page)).toContainText('1 корабль');
  await expect(page.getByRole('region', { name: 'Самолёты', exact: true })).toContainText('1 самолёт');
  await press(page, 'KZR123');
  await expect(page).toHaveURL(/fo=aircraft/);
});

test('why there is nothing, and what is only a part, is said in words', async ({ page }) => {
  await open(page, '/#at=44.2,50.6,6&fly=ships', refused('needs_key'));
  await expect(plate(page)).toContainText('нужен ключ AISHub');
  await expect(plate(page)).toContainText('вводит администратор');
  await expect(plate(page).getByRole('link', { name: 'Где получить ключ' })).toHaveAttribute('href', 'https://www.aishub.net/join-us');
  await page.unrouteAll();
  await open(page, '/#at=44.3,50.6,6&fly=ships', refused('air_gapped'));
  await page.reload();
  await expect(plate(page)).toContainText('Сервер работает без интернета');
  await expect(plate(page).getByRole('link')).toHaveCount(0);
  await page.unrouteAll();
  const asked = await open(page, '/#at=44.2,50.6,1.5&fly=ships', { total: 41_234 });
  await page.reload();
  await expect(plate(page)).toContainText(/41\s234\sкорабля/);
  await expect(plate(page)).toContainText('Издали показана только часть: 1.');
  expect([...asked.at(-1)!.keys()]).toEqual([]);
  await page.unrouteAll();
  await open(page, '/#at=44.2,50.6,6&fly=ships', { ships: [], total: 0, sources: [{ ...HUB, missing: 'needs_key' }, source('digitraffic-ships', 'Fintraffic')] });
  await page.reload();
  await expect(plate(page)).toContainText('Видна только Балтика.');
  await plate(page).getByRole('button', { name: 'Показать Балтику' }).click();
  await expect(page).toHaveURL(/at=59\.6/, { timeout: 30_000 });
});

test('a link to a ship that is not heard', async ({ page }) => {
  await open(page, '/#at=44.2,50.6,8&p=flyer&fo=ship/230679000');
  await expect(sheet(page)).toContainText('Этого корабля не слышно');
});

for (const theme of THEMES)
  test(`the plate and the card are readable, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
    await open(page, '/#at=44.2,50.6,9&fly=ships&p=flyer&fo=ship/436000123', { sources: [{ ...HUB, missing: 'needs_key' }, source('digitraffic-ships', 'Fintraffic')] });
    await expect(sheet(page)).toContainText('AKTAU STAR', { timeout: 30_000 });
    for (const [width, height] of SIZES) {
      await page.setViewportSize({ width, height });
      await look(page, 'ships');
    }
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.locator('#mode-view').hover();
    await expect(page.getByRole('switch', { name: 'Корабли' })).toBeVisible();
    await look(page, 'ships-column');
  });
