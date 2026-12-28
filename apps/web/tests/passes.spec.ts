/* What passes over a place: in the card of the place and in that of a satellite. The answers are made here. */
import { expect, type Page, test } from '@playwright/test';
import { look, SIZES, THEMES } from './look';

const sheet = (p: Page) => p.locator('#sheet');
const source = { id: 'celestrak-satellites', names: { ru: 'Спутники Земли (CelesTrak)' }, license: 'LicenseRef-CelesTrak', attribution: 'CelesTrak', url: 'https://celestrak.org/', notice: '' };
const HOUR = 60;

function answer(one: boolean) {
  const at = (minutes: number, azimuth: number, elevation: number) => ({ time: new Date(Date.now() + minutes * 60_000).toISOString(), azimuth, elevation });
  const pass = (from: number, o: object) => ({ id: 25544, name: 'ISS (ZARYA)', kind: 'station', start: at(from, 270, 10), highest: at(from + 3, 200, 80), end: at(from + 6, 135, 10), lit: null, eye: false, ...o });
  const lit = (from: number) => ({ start: at(from + 2, 270, 30), highest: at(from + 3, 200, 60), end: at(from + 6, 135, 10) });
  return {
    fetched: at(0, 0, 0).time, from: at(0, 0, 0).time, to: at(48 * HOUR, 0, 0).time, above: 10, outdated: [], source,
    passes: [
      pass(-3, {}),
      ...(one ? [] : [pass(3 * HOUR, { id: 39731, name: 'KAZEOSAT 1', kind: 'kazakhstan', lit: lit(3 * HOUR) })]),
      pass(30 * HOUR, { lit: lit(30 * HOUR), eye: true }),
      pass(32 * HOUR, {}), pass(33 * HOUR, {}), pass(34 * HOUR, {}),
    ],
    always: one ? [] : [{ id: 39728, name: 'KAZSAT-3', kind: 'kazakhstan', azimuth: 190, elevation: 31 }],
  };
}

async function open(page: Page, hash: string, o: { off?: boolean } = {}) {
  const asked: URLSearchParams[] = [];
  await page.route(/\/api\/v1\/live\/passes\?/, (r) => {
    const q = new URL(r.request().url()).searchParams;
    asked.push(q);
    return o.off ? r.fulfill({ status: 409, json: { error: { code: 'disabled', message: 'x' } } }) : r.fulfill({ json: answer(q.has('satellite')) });
  });
  const now = Date.now() / 1000;
  await page.route(/\/api\/v1\/live\/satellites$/, (r) =>
    r.fulfill({ json: { fetched: new Date().toISOString(), fresh_for: 172800, source, kinds: ['other', 'station'], names: ['ISS (ZARYA)'], kind: [1], orbits: [[25544, now, 15.49, 0.0005, 51.63, 247.4, 130.5, 325, 0.00015]] } }));
  await page.route(/\/api\/v1\/live\/satellites\/\d+$/, (r) => r.fulfill({ json: { id: 25544, name: 'ISS (ZARYA)', kind: 'station', designator: '1998-067A', epoch: new Date().toISOString(), period: 92.9, inclination: 51.63, status: '+', owner: 'ISS', launched: '1998-11-20', site: 'TYMSC', apogee: 421, perigee_height: 413 } }));
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return asked;
}
const HERE = '/#at=51.13,71.43,11&p=here&here=51.13,71.43';

test('the card of a place tells first of what is seen, and leads to the satellite', async ({ page }) => {
  const asked = await open(page, HERE);
  const part = sheet(page).getByRole('region', { name: 'Что пролетит над головой' });
  const rows = part.getByRole('button', { name: /МКС|KAZEOSAT/ });
  await expect(rows).toHaveCount(4);
  await expect(rows.nth(0)).toContainText(/МКС.*4\sмин, с запада на юго-восток, высоко.*видно глазом/);
  await expect(rows.nth(1)).toContainText(/Сейчас, ещё [23]\sмин, с запада на юго-восток, почти над головой/);
  await expect(rows.nth(2)).toContainText(/KAZEOSAT 1.*освещён Солнцем/);
  await expect(rows.nth(2)).not.toContainText('видно глазом');
  await expect(part).toContainText('Всегда на небе: KAZSAT-3 на юге, на средней высоте.');
  await expect(part).toContainText('CelesTrak');
  await part.getByRole('button', { name: 'Показать ещё 2' }).click();
  await expect(rows).toHaveCount(6);
  await rows.nth(0).click();
  await expect(page).toHaveURL(/fo=satellite\/25544/);
  await expect(sheet(page).getByRole('heading', { name: /^Когда пролетит: / })).toBeVisible({ timeout: 30_000 });
  await expect(sheet(page)).toContainText('видно глазом');
  await expect.poll(() => asked.at(-1)!.toString()).toBe('lon=71.43&lat=51.13&satellite=25544');
});

test('while the source is off nothing is said and nobody is asked again', async ({ page }) => {
  const asked = await open(page, HERE, { off: true });
  await expect.poll(() => asked.length).toBe(1);
  await expect(sheet(page)).not.toContainText('пролетит');
  await page.evaluate(() => (location.hash = '#at=51.13,71.43,11&p=here&here=51.2,71.5'));
  await expect(sheet(page)).toContainText('51.20000');
  await page.waitForTimeout(500);
  expect(asked.length).toBe(1);
});

test('a satellite is told of for the centre of the map, and for the reader when that is wished', async ({ page, context }) => {
  await context.grantPermissions(['geolocation']);
  await context.setGeolocation({ latitude: 43.23891, longitude: 76.88971 });
  const asked = await open(page, '/#at=51.13,71.43,6&p=flyer&fo=satellite/25544');
  await expect(sheet(page)).toContainText('Место взято по центру карты.', { timeout: 30_000 });
  expect(asked.at(-1)!.toString()).toBe('lon=71.4&lat=51.1&satellite=25544');
  await sheet(page).getByRole('button', { name: 'Показать для моего места' }).click();
  await expect(sheet(page).getByRole('heading', { name: 'Когда пролетит над вами' })).toBeVisible();
  // No more exact than is needed.
  await expect.poll(() => asked.at(-1)!.toString()).toBe('lon=76.9&lat=43.2&satellite=25544');
});

for (const theme of THEMES)
  test(`passes are readable, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
    await open(page, HERE);
    for (const [name, hash] of [['passes-here', null], ['passes-of', '#at=51.13,71.43,6&p=flyer&fo=satellite/25544']] as const) {
      if (hash) await page.evaluate((h) => (location.hash = h), hash);
      await expect(sheet(page)).toContainText(/видно глазом/, { timeout: 30_000 });
      for (const [width, height] of SIZES) {
        await page.setViewportSize({ width, height });
        await sheet(page).getByText('видно глазом').first().scrollIntoViewIfNeeded();
        await look(page, name);
      }
    }
  });
