/* What Jafari Nano makes to be shown elsewhere: charts, slides, a screen for a hall, a map for another site. */
import { readFileSync } from 'node:fs';
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

const answer = (p: Page) => p.locator('.nano__answer');
async function open(page: Page) {
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.goto('/#at=48,68,4');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
}
const ask = async (page: Page, text: string) => {
  await page.locator('#nano-input').fill(text);
  await page.locator('#nano-input').press('Enter');
};
const TABLE = 'Филиал;Город;Широта;Долгота;Выручка\nА;Алматы;43.25;76.92;100\nБ;Астана;51.13;71.43;40\nВ;Алматы;43.22;76.88;60\n';
const give = (page: Page) => page.locator('.nano__line input[type=file]').setInputFiles({ name: 'vymysel.csv', mimeType: 'text/csv', buffer: Buffer.from(TABLE) });

test('slides are made of a table', async ({ page }) => {
  test.setTimeout(200_000);
  await open(page);
  await give(page);
  const file = page.waitForEvent('download', { timeout: 180_000 });
  await ask(page, 'Сделай PowerPoint по моей таблице');
  const got = await file;
  expect(got.suggestedFilename()).toBe('Jafari-Maps-vymysel.pptx');
  const bytes = readFileSync(await got.path());
  expect(bytes.subarray(0, 2).toString()).toBe('PK');
  expect(bytes.includes('ppt/media/image1.jpeg')).toBe(true);
  await expect(answer(page)).toContainText('Презентация готова');
});

test('a screen for a hall hides all but the map, and any key ends it', async ({ page }) => {
  await open(page);
  await ask(page, 'Режим витрины');
  await expect(page.locator('.showcase__clock')).toBeVisible();
  await expect(page.locator('.controls')).toBeHidden();
  await expect(page.locator('.credit')).toBeVisible();
  await page.waitForTimeout(1000);
  await page.keyboard.press('a');
  await expect(page.locator('.showcase')).toHaveCount(0);
  await expect(page.locator('.controls')).toBeVisible();
});

test('the page for other sites has the map and a way to the whole of it', async ({ page }) => {
  await page.goto('/embed#at=43.25,76.92,11');
  await expect(page.getByRole('link', { name: 'Jafari Maps' })).toHaveAttribute('href', /^\/#at=43\.25/);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await expect(page.locator('.console, #mode-nano')).not.toBeVisible();
  await expect(page.locator('.credit')).toContainText('OpenStreetMap');
});

for (const theme of THEMES)
  test(`charts and forms look well: ${theme}`, async ({ page }) => {
    await open(page);
    await give(page);
    for (const [text, name] of [['График выручки по городам', 'chart'], ['Мой сценарий показа', 'script'], ['Поставь логотип компании в отчёты', 'brand'], ['Дай код для сайта', 'widget']] as const) {
      await ask(page, text);
      await expect(answer(page).locator('.chart, .deck').first()).toBeVisible();
      await look(page, `nano-deck-${name}-${theme}`);
    }
  });
