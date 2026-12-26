/* A talk with Jafari Nano: what goes on from the last request is read in the browser, without the model. */
import { expect, type Page, test } from '@playwright/test';

const nano = (p: Page) => p.locator('.nano');
const line = (p: Page) => p.locator('#nano-input');
const heading = (p: Page, name: string) => nano(p).getByRole('heading', { name, exact: true });

async function open(page: Page) {
  const asked: string[] = [];
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/plan$/, (r) => {
    asked.push(r.request().postDataJSON().text);
    return r.fulfill({ json: { plan: null, ms: 900 } });
  });
  await page.goto('/#at=51.13,71.43,9');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(line(page)).toBeFocused();
  return asked;
}
const ask = async (page: Page, text: string) => {
  await line(page).fill(text);
  await line(page).press('Enter');
};
/** The show is left where it is: its end is not waited for. */
const stop = async (page: Page) => {
  // Not above the clouds on the way, but where the words are.
  await expect(nano(page).locator('.nano__words[data-there]')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(nano(page)).toHaveAttribute('data-phase', 'done');
};
const zoom = (page: Page) => Number(/at=[-\d.]+,[-\d.]+,([\d.]+)/.exec(page.url())?.[1]);
/** What the buttons of the map say, also while they are hidden. */
const shown = async (page: Page) => Number(/\d+,\d/.exec((await page.locator('.controls').textContent())!)?.[0].replace(',', '.'));
/** The address follows a camera that has come to rest; on a slow computer it is late. */
const rested = async (page: Page) => {
  let before = '';
  await expect.poll(async () => {
    const same = page.url() === before && Math.abs((await shown(page)) - zoom(page)) < 0.06;
    before = page.url();
    return same;
  }, { intervals: [1500], timeout: 30_000 }).toBe(true);
  return zoom(page);
};

test('the camera is led by words, and what was said stays', async ({ page }) => {
  const asked = await open(page);
  // Also when nothing has been shown yet.
  const start = await rested(page);
  await ask(page, 'ближе');
  await expect.poll(() => zoom(page)).toBeGreaterThan(start + 1);
  await expect(line(page)).toHaveValue('');
  await expect(line(page)).toBeFocused();

  await ask(page, 'лети в Астану');
  await expect(heading(page, 'Астана')).toBeVisible();
  // The words come as the dive begins: from high above there is nowhere farther to go.
  await expect.poll(() => shown(page), { timeout: 40_000 }).toBeGreaterThan(8);
  await stop(page);
  const there = await rested(page);
  await ask(page, 'отдали немного');
  await expect.poll(() => zoom(page)).toBeLessThan(there - 0.5);
  await expect(heading(page, 'Астана')).toBeVisible();
  await ask(page, 'повернись');
  await ask(page, 'сверху');
  await rested(page);
  await expect(heading(page, 'Астана')).toBeVisible();
  // It ends at the whole planet and says so.
  for (let i = 0; i < 6; i++) {
    await ask(page, 'намного дальше');
    await rested(page);
  }
  expect(zoom(page)).toBeGreaterThan(1.6);
  await expect(nano(page).getByRole('alert')).toContainText('видна вся планета');
  await expect(heading(page, 'Астана')).toBeVisible();
  expect(asked).toEqual([]);
});

test('Escape stops a turn round the place before it closes', async ({ page }) => {
  await open(page);
  await ask(page, 'вокруг');
  await page.waitForTimeout(2500);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(500);
  await expect(nano(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(nano(page)).toBeHidden();
});

test('another place, a comparison and the next one go on from the last request', async ({ page }) => {
  const asked = await open(page);
  await ask(page, 'лети в Астану');
  await expect(heading(page, 'Астана')).toBeVisible();
  await stop(page);
  await ask(page, 'а Шымкент?');
  await expect(heading(page, 'Шымкент')).toBeVisible();
  await stop(page);
  await ask(page, 'сравни с Алматы');
  await expect(heading(page, 'Шымкент')).toBeVisible();
  await stop(page);
  await expect(nano(page).getByRole('columnheader')).toHaveText(['Шымкент', 'Алматы']);
  await ask(page, 'следующий');
  await expect(heading(page, 'Алматы')).toBeVisible();
  await stop(page);
  await ask(page, 'следующий');
  await expect(nano(page).getByRole('alert')).toContainText('последнее место');
  await expect(nano(page).getByRole('columnheader')).toHaveCount(2);
  await ask(page, 'ещё раз');
  await expect(heading(page, 'Шымкент')).toBeVisible();
  expect(asked).toEqual([]);
});

test('night and day come without a new flight', async ({ page }) => {
  await open(page);
  await ask(page, 'лети в Астану');
  await expect(heading(page, 'Астана')).toBeVisible();
  await stop(page);
  await page.waitForTimeout(1500);
  const at = await rested(page);
  // Nothing is looked for by its name, so a slow index changes nothing.
  const looked: string[] = [];
  page.on('request', (q) => /\/search\?/.test(q.url()) && looked.push(q.url()));
  for (const words of ['а теперь ночью', 'днём', 'как сейчас']) {
    await ask(page, words);
    await expect(nano(page)).toHaveAttribute('data-phase', 'done');
    await expect(heading(page, 'Астана')).toBeVisible();
  }
  expect(await rested(page)).toBeCloseTo(at, 1);
  expect(looked).toEqual([]);
});

test('what was looked at comes back when nothing was understood', async ({ page }) => {
  await open(page);
  await ask(page, 'абракадабра швабра кадабра');
  await expect(nano(page).getByRole('alert')).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => shown(page), { timeout: 30_000 }).toBeCloseTo(9, 1);
});

test('without a past it says what is missing', async ({ page }) => {
  await open(page);
  for (const [words, reply] of [['а погода там?', 'о каком месте речь'], ['сравни с Лондоном', 'С чем сравнить?'], ['ещё раз', 'Повторять пока нечего']] as const) {
    await ask(page, words);
    await expect(nano(page).getByRole('alert')).toContainText(reply);
  }
});
