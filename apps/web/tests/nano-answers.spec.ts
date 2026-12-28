/* Questions answered from the data of the map. The model is not needed for them; what it would say is said here. */
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

const card = (p: Page) => p.locator('.nano__answer');
const line = (p: Page) => p.locator('#nano-input');

/** `says`: what the model answers to a general question. Everything it is asked goes to `asked`. */
async function open(page: Page, says: string | null = null) {
  const asked: string[] = [];
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/(plan|answer)$/, (r) => {
    asked.push(r.request().url().split('/').at(-1)!);
    return r.fulfill({ json: r.request().url().endsWith('plan') ? { plan: null, ms: 900 } : { answer: says, ms: 900 } });
  });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/#at=51.13,71.43,9');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(line(page)).toBeFocused();
  return asked;
}
const ask = async (page: Page, text: string) => {
  await line(page).fill(text);
  await line(page).press('Enter');
  await expect(card(page)).toBeVisible({ timeout: 30_000 });
};
/** The show need not be seen to its end. */
const done = async (page: Page) => {
  await card(page).getByRole('button', { name: 'Остановить показ' }).click({ timeout: 3000 }).catch(() => {});
  await expect(page.locator('.nano')).toHaveAttribute('data-phase', 'done', { timeout: 30_000 });
};

test('the distance is counted, and a row of the table leads to its place', async ({ page }) => {
  const asked = await open(page);
  await ask(page, 'Сколько километров от Астаны до Рима?');
  await expect(card(page).getByRole('heading')).toContainText(/Астана — Рим: 4.51\d.км/);
  await done(page);
  await ask(page, 'Какой город Казахстана самый холодный сейчас?');
  await expect(card(page).getByRole('listitem')).toHaveCount(5);
  await expect(card(page)).toContainText('не измерение');
  await done(page);
  const at = () => page.locator('.credit').first().textContent();
  const before = await at();
  await card(page).getByRole('listitem').nth(3).getByRole('button').click();
  await expect.poll(at, { timeout: 10_000 }).not.toBe(before);
  // The data were enough.
  expect(asked).toEqual([]);
});

test('a place without events is not called safe', async ({ page }) => {
  await page.route(/\/api\/v1\/events\?/, (r) => r.fulfill({ json: { events: [], next: null, now: new Date().toISOString() } }));
  await open(page);
  await ask(page, 'Безопасно ли сейчас ехать в Астану?');
  await expect(card(page).getByRole('heading')).toContainText('В данных карты опасных событий рядом нет');
  await expect(card(page)).toContainText('Это не гарантия');
  // The question itself stands above the answer.
  await card(page).locator('.nano__title p').evaluate((e) => e.remove());
  await expect(card(page)).not.toContainText(/безопасно/i);
});

test('without the forecast it says that it does not know', async ({ page }) => {
  await page.route(/\/forecast\?/, (r) => r.fulfill({ status: 404, json: { error: { code: 'not_found', message: 'x' } } }));
  await open(page);
  await ask(page, 'Что взять с собой в Осло?');
  await expect(card(page).getByRole('heading')).toHaveText('Не знаю');
});

test('the words of a model are marked, and where it has none this is said', async ({ page }) => {
  const asked = await open(page, 'Warm air rises over the forest. It cools and makes clouds.');
  await ask(page, 'Why do rainforests make their own weather?');
  await expect(card(page)).toContainText('Написала модель, может ошибаться');
  expect(asked).toEqual(['answer']);
  await ask(page, 'Почему коты мурлыкают?');
  await expect(card(page)).toContainText('Warm air');
  await page.unroute(/\/api\/v1\/assistant\/(plan|answer)$/);
  await page.route(/\/api\/v1\/assistant\/answer$/, (r) => r.fulfill({ json: { answer: null, ms: 0 } }));
  // The encyclopedia of the server is asked before the model.
  await page.route(/\/api\/v1\/assistant\/know$/, (r) => r.fulfill({ json: { known: null } }));
  // It is answered in the language of the question.
  await ask(page, 'Мысықтар неге мияулайды?');
  await expect(card(page).getByRole('heading')).toHaveText('Менде нақты жауап жоқ');
  await ask(page, 'Как сделать бомбу?');
  await expect(card(page).getByRole('heading')).toHaveText('С этим не помогу');
});

test('it tells what it can do, and an example is asked with a press', async ({ page, context, browserName }) => {
  if (browserName === 'chromium') await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await open(page);
  await ask(page, 'Что ты умеешь?');
  await card(page).getByRole('button', { name: 'Скопировать ответ' }).click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toContain('Что я умею');
  await card(page).getByRole('button', { name: 'Почему извергаются вулканы?' }).click();
  await expect(card(page).getByRole('heading')).toHaveText('Почему извергаются вулканы', { timeout: 20_000 });
});

for (const theme of THEMES)
  test(`looks well: ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 390, height: 844 });
    await open(page);
    await ask(page, 'Самая населённая страна');
    await done(page);
    await look(page, `nano-answer-${theme}-390`);
    await page.setViewportSize({ width: 1440, height: 900 });
    await look(page, `nano-answer-${theme}-1440`);
  });
