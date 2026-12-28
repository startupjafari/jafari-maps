/* Requests that are kept in the browser and given to others by a link. */
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

const line = (p: Page) => p.locator('#nano-input');
const nano = (p: Page) => p.locator('.nano');
const asked: string[] = [];

async function visit(page: Page, hash = '#at=51.13,71.43,9') {
  asked.length = 0;
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/(plan|answer)$/, (r) => {
    asked.push(r.request().postDataJSON().text);
    return r.fulfill({ json: r.request().url().endsWith('plan') ? { plan: null, ms: 900 } : { answer: null, ms: 0 } });
  });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(`/${hash}`);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}
const open = async (page: Page) => {
  await page.locator('#mode-nano').click();
  await expect(line(page)).toBeFocused();
};
const done = (page: Page) => expect(nano(page)).toHaveAttribute('data-phase', 'done', { timeout: 60_000 });

test('a request is kept, shown again, renamed and deleted', async ({ page }) => {
  await visit(page);
  await open(page);
  await expect(page.locator('.nano__saved')).toHaveCount(0);
  await line(page).fill('лети в Астану');
  await line(page).press('Enter');
  await done(page);
  const star = nano(page).getByRole('button', { name: 'Сохранить просьбу' });
  await star.click();
  await expect(nano(page).getByRole('button', { name: 'Убрать из сохранённых' })).toHaveAttribute('aria-pressed', 'true');

  await page.reload();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await open(page);
  const list = page.getByRole('list', { name: 'Сохранённые' });
  await list.getByRole('button', { name: 'Изменить сохранённые' }).click();
  const name = page.getByRole('textbox', { name: /^Название/ });
  await name.fill('Столица');
  await page.getByRole('button', { name: 'Готово' }).click();
  await list.getByRole('button', { name: 'Столица' }).click();
  await expect(nano(page).getByRole('heading', { name: 'Астана', exact: true })).toBeVisible({ timeout: 30_000 });
  await done(page);

  await page.getByRole('button', { name: 'Закрыть', exact: true }).click();
  await open(page);
  await list.getByRole('button', { name: 'Изменить сохранённые' }).click();
  await page.getByRole('button', { name: 'Удалить: Столица' }).click();
  await expect(list).toHaveCount(0);
});

test('a link with a simple show runs it, and the address does not keep the words', async ({ page }) => {
  await visit(page, `#at=51.13,71.43,9&ask=${encodeURIComponent('лети в Алматы')}`);
  await expect(nano(page).getByRole('heading', { name: 'Алматы', exact: true })).toBeVisible({ timeout: 60_000 });
  await done(page);
  expect(page.url()).not.toContain('ask=');
});

test('a link with anything else waits for a press', async ({ page }) => {
  await visit(page, `#at=51.13,71.43,9&ask=${encodeURIComponent('почему небо\u202e такое\nсинее <img src=x onerror=alert(1)>')}`);
  await expect(line(page)).toHaveValue('почему небо такое синее <img src=x onerror=alert(1)>', { timeout: 30_000 });
  await expect(page.getByText('Просьба пришла по ссылке')).toBeVisible();
  await page.waitForTimeout(1500);
  expect(asked).toEqual([]);
  await expect(nano(page)).toHaveAttribute('data-phase', 'idle');
});

for (const [w, h] of [[1280, 720], [412, 860]] as const)
  for (const colorScheme of THEMES)
    test(`the list and the star, ${w} ${colorScheme}`, async ({ page }) => {
      await page.setViewportSize({ width: w, height: h });
      await page.addInitScript(() => localStorage.setItem('jm.nano-saved', JSON.stringify([{ text: 'лети в Астану', name: 'Столица' }, { text: 'сравни Рим и Париж', name: 'Рим или Париж: где сейчас теплее и где живёт больше людей' }, { text: 'а в Риме?', name: 'Рим', plan: { do: 'show', places: ['Рим'], topic: 'weather' } }])));
      await visit(page);
      await page.emulateMedia({ colorScheme });
      await open(page);
      await expect(page.getByRole('list', { name: 'Сохранённые' })).toBeVisible();
      await look(page, 'nano-saved');
      await page.getByRole('button', { name: 'Изменить сохранённые' }).click();
      await look(page, 'nano-saved-edit');
      await page.getByRole('button', { name: 'Готово' }).click();
      await page.getByRole('button', { name: 'Столица' }).click();
      await done(page);
      await look(page, 'nano-star');
    });
