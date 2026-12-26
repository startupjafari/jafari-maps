/* What an organization decides about Jafari Nano: its commands, closed skills, the journal. Needs a server of its own that nobody has set up: TOKEN=<its code>. */
import { expect, type Page, test } from '@playwright/test';

const { TOKEN, LOOK } = process.env;
test.skip(!TOKEN, 'needs a new server and its setup code');
const PASSWORD = 'correct horse battery';
const nano = (p: Page) => p.locator('.nano');
const line = (p: Page) => p.locator('#nano-input');
const title = (p: Page, name: string | RegExp) => nano(p).getByRole('heading', { name, exact: true });
const look = async (page: Page, name: string) => {
  if (!LOOK) return;
  await page.waitForTimeout(600);
  await page.screenshot({ path: `${LOOK}/${name}.png` });
};
const ask = async (page: Page, text: string) => {
  await line(page).fill(text);
  await line(page).press('Enter');
};

test('commands of an organization, a skill that is closed, and what is kept', async ({ page, request, baseURL, browser }) => {
  test.setTimeout(240_000);
  const headers = { origin: new URL(baseURL!).origin };
  const r = await request.post('/api/v1/auth/setup', { headers, data: { token: TOKEN, organization: 'Проверка', login: 'owner', name: 'Владелец', password: PASSWORD } });
  expect(r.ok(), await r.text()).toBe(true);
  const signed = await page.request.post('/api/v1/auth/login', { headers, data: { login: 'owner', password: PASSWORD } });
  expect(signed.ok(), await signed.text()).toBe(true);
  await page.goto('/#at=43.238,76.945,13');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();

  await ask(page, 'команды организации');
  await expect(title(page, 'Команды организации')).toBeVisible();
  await nano(page).getByRole('button', { name: 'Новая команда' }).click();
  await nano(page).getByRole('textbox').first().fill('Утренний обход');
  await nano(page).getByRole('textbox').nth(1).fill('светлая тема\nпокажи Астану');
  await look(page, 'command-new');
  await nano(page).getByRole('button', { name: 'Сохранить', exact: true }).click();
  await expect(nano(page)).toContainText('Утренний обход');
  await look(page, 'commands');
  await ask(page, 'утренний обход');
  const steps = nano(page).getByRole('group', { name: 'Ход просьбы' });
  await expect(steps.getByRole('listitem')).toHaveCount(2);
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(steps.locator('[aria-current]')).toContainText('Астану', { timeout: 20_000 });

  await page.goto('/#admin/nano');
  const tab = page.getByRole('tabpanel').or(page.getByRole('dialog')).first();
  await expect(page.getByRole('heading', { name: 'Telegram' })).toBeVisible();
  await expect(tab).toBeVisible();
  await look(page, 'admin');
  await page.getByRole('switch').first().click();
  await expect.poll(async () => (await (await page.request.get('/api/v1/assistant/rules')).json()).journal).toBe(true);
  await page.getByRole('heading', { name: 'Telegram' }).scrollIntoViewIfNeeded();
  await look(page, 'admin-more');

  // Routes are left to those who have signed in.
  const put = await page.request.put('/api/v1/assistant/rules', { headers, data: { journal: true, skills: { routes: 'viewer' } } });
  expect(put.ok(), await put.text()).toBe(true);
  const guest = await (await browser.newContext({ baseURL, locale: 'ru-RU' })).newPage();
  await guest.goto('/#at=43.238,76.945,13');
  await expect(guest.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await guest.locator('#mode-nano').click();
  await ask(guest, 'маршрут от Алматы до Астаны');
  await expect(nano(guest)).toContainText(/закры/i, { timeout: 20_000 });
  await look(guest, 'closed');
  const refused = await guest.request.post('/api/v1/route', { headers, data: {} });
  expect(refused.status()).toBe(403);
  await ask(guest, 'свари мне кофе');
  await expect.poll(async () => JSON.stringify(await (await page.request.get('/api/v1/assistant/journal')).json()), { timeout: 20_000 }).toContain('свари мне кофе');
});
