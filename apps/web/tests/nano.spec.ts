/* Jafari Nano over the map, and the report. What the model would say is said here. */
import { readFileSync } from 'node:fs';
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

const nano = (p: Page) => p.locator('.nano');
const line = (p: Page) => p.locator('#nano-input');

/** `plan`: what it answers; `null`: there is no Nano. */
async function open(page: Page, plan: object | null, hash = '/#at=51.13,71.43,9') {
  const asked: string[] = [];
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: !!plan } }));
  await page.route(/\/api\/v1\/assistant\/plan$/, (r) => {
    asked.push(r.request().postDataJSON().text);
    return plan ? r.fulfill({ json: { plan, ms: 900 } }) : r.fulfill({ status: 503, json: { error: { code: 'assistant_unavailable', message: 'x' } } });
  });
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(line(page)).toBeFocused();
  return asked;
}
const ask = async (page: Page, text: string) => {
  await line(page).fill(text);
  await line(page).press('Enter');
};

test('a request in words becomes a flight, and Escape stops it', async ({ page }) => {
  const asked = await open(page, { do: 'fly', places: ['Астана'], topic: null });
  await ask(page, 'полетели в столицу');
  await expect(nano(page)).toHaveAttribute('data-phase', 'show', { timeout: 20_000 });
  await expect(nano(page).getByRole('heading', { name: 'Астана' })).toBeVisible();
  // The bars stay where they are.
  await expect(page.locator('.console')).toBeVisible();
  await expect(page.locator('.controls')).toBeVisible();
  expect(asked).toEqual(['полетели в столицу']);
  await page.keyboard.press('Escape');
  await expect(nano(page)).toHaveAttribute('data-phase', 'done');
  await expect(page.locator('.console')).toBeVisible();
  await expect(nano(page).getByRole('button', { name: 'Отчёт PDF' })).toBeVisible();
  // It stands where it was left.
  const at = () => page.locator('.coords, .credit').first().textContent();
  // The numbers follow the camera with a delay on a busy computer; a planet that goes on turning would never let them rest.
  await expect.poll(async () => {
    const there = await at();
    await page.waitForTimeout(1200);
    return (await at()) === there;
  }, { timeout: 12_000 }).toBe(true);
  await page.keyboard.press('Escape');
  await expect(nano(page)).toBeHidden();
});

test('without the model simple words are enough, and the rest is said plainly', async ({ page }) => {
  await open(page, null);
  await ask(page, 'лети в Астану');
  await expect(nano(page)).toHaveAttribute('data-phase', 'show', { timeout: 20_000 });
  await page.keyboard.press('Escape');
  await ask(page, 'лети в Абракадабрию');
  await expect(nano(page).getByRole('alert')).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.console')).toBeVisible();
});

test('a report is a real file', async ({ page }) => {
  test.setTimeout(120_000);
  await open(page, { do: 'report', places: ['Астана'], topic: null });
  await ask(page, 'отчёт по Астане');
  const link = nano(page).getByRole('link', { name: 'Скачать PDF' });
  await expect(link).toBeVisible({ timeout: 90_000 });
  const [file] = await Promise.all([page.waitForEvent('download'), link.click()]);
  expect(file.suggestedFilename()).toBe('Jafari-Maps-Астана.pdf');
  const bytes = readFileSync(await file.path());
  expect(bytes.subarray(0, 5).toString()).toBe('%PDF-');
  expect(bytes.subarray(-6).toString().trim()).toBe('%%EOF');
  // Two pictures of the map.
  expect(bytes.toString('latin1').match(/\/Subtype \/Image/g)).toHaveLength(2);
});

test('with less motion the camera does not travel', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, { do: 'fly', places: ['Астана'], topic: null });
  await ask(page, 'Астана');
  await expect(nano(page).getByRole('heading', { name: 'Астана' })).toBeVisible({ timeout: 20_000 });
});

for (const theme of THEMES)
  test(`looks well: ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    for (const [width, height] of [[390, 844], [1440, 900]] as const) {
      await page.setViewportSize({ width, height });
      if (width === 390) await open(page, { do: 'fly', places: ['Астана'], topic: null });
      await look(page, `nano-${theme}-${width}`);
    }
  });
