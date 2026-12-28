/* Changes the state of the server, so it runs only on one started for it:
 *   SETUP_TOKEN=<from the log of a new server> BASE_URL=… pnpm test:e2e account */
import { randomUUID } from 'node:crypto';
import { expect, type Page, test } from '@playwright/test';

const token = process.env.SETUP_TOKEN;
test.skip(!token, 'SETUP_TOKEN of a fresh server is not set');
test.describe.configure({ mode: 'serial' });

const AT = '#at=43.2389,76.9455,14';
const [first, second, viewer] = [randomUUID(), randomUUID(), randomUUID()];
const sheet = (p: Page) => p.locator('#sheet');
const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const account = (p: Page) => p.locator('#account-menu');

async function signIn(page: Page, login: string, password: string) {
  await page.goto(`/${AT}`);
  await page.locator('#account').click();
  await dialog(page).getByLabel('Логин').fill(login);
  await dialog(page).getByLabel('Пароль', { exact: true }).fill(password);
  await dialog(page).getByRole('button', { name: 'Войти' }).click();
  await expect(dialog(page)).toBeHidden();
}

test('first run: creates the owner', async ({ page }) => {
  // A place saved before there was an account.
  await page.goto(`/${AT}&here=43.2389,76.9455`);
  await sheet(page).getByRole('button', { name: 'В избранное' }).click();
  await page.getByRole('button', { name: 'Первый запуск' }).click();
  await dialog(page).getByLabel('Код первого запуска').fill('wrong-token');
  await dialog(page).getByLabel('Организация').fill('Jafari');
  await dialog(page).getByLabel('Имя').fill('Владелец карты');
  await dialog(page).getByLabel('Логин').fill('owner');
  await dialog(page).getByLabel('Пароль', { exact: true }).fill(first);
  const create = dialog(page).getByRole('button', { name: 'Создать владельца' });
  await create.click();
  await expect(dialog(page).getByText('Код не подходит')).toBeVisible();
  await dialog(page).getByLabel('Код первого запуска').fill(token!);
  await create.click();
  await page.locator('#account').click();
  await expect(account(page).getByText('Владелец, Jafari')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(account(page)).toBeHidden();
  await expect(sheet(page)).toBeVisible();

  await page.locator('#mode-places').click();
  await sheet(page).getByRole('button', { name: /Перенести в учётную запись 1 место/ }).click();
  await expect(sheet(page).locator('.item')).toHaveCount(1);
  await expect(sheet(page).getByText('только в этом браузере')).toBeHidden();
});

test('owner: password, places on the server, layers', async ({ page, browser }) => {
  await signIn(page, 'owner', first);
  await page.locator('#account').click();
  await account(page).getByRole('button', { name: 'Сменить пароль' }).click();
  await dialog(page).getByLabel('Текущий пароль').fill('not the password');
  await dialog(page).getByLabel('Новый пароль').fill(second);
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page).getByText('Пароль не подходит')).toBeVisible();
  await dialog(page).getByLabel('Текущий пароль').fill(first);
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page)).toBeHidden();

  await page.locator('#mode-places').click();
  await page.locator('input[type=file]').setInputFiles({
    name: 'Участок.geojson',
    mimeType: 'application/geo+json',
    buffer: Buffer.from('{"type":"Feature","properties":{"name":"Парк"},"geometry":{"type":"Polygon","coordinates":[[[76.93,43.23],[76.95,43.23],[76.95,43.25],[76.93,43.23]]]}}'),
  });
  await expect(sheet(page).locator('.layer')).toContainText('Участок');

  // Another browser of the same person sees both.
  const other = await (await browser.newContext({ locale: 'ru-RU' })).newPage();
  await signIn(other, 'owner', second);
  await other.locator('#mode-places').click();
  await expect(sheet(other).locator('.item')).toHaveCount(1);
  await expect(sheet(other).locator('.layer')).toHaveCount(1);
  await other.context().close();
});

test('owner manages users and keys; the audit shows it', async ({ page, browser }) => {
  await signIn(page, 'owner', second);
  await page.locator('#account').click();
  await account(page).getByRole('button', { name: 'Управление' }).click();
  await expect(page.getByRole('region', { name: 'Обновления', exact: true })).toBeVisible();
  await expect(page.locator('.admin')).toContainText('Казахстан');

  await page.getByRole('button', { name: 'Пользователи' }).click();
  await page.getByRole('button', { name: 'Добавить пользователя' }).click();
  await dialog(page).getByLabel('Имя').fill('Читатель');
  await dialog(page).getByLabel('Логин').fill('reader');
  await dialog(page).getByRole('combobox', { name: 'Роль' }).click();
  await page.getByRole('option', { name: 'Читатель' }).click();
  await dialog(page).getByLabel('Начальный пароль').fill(viewer);
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(page.locator('.table')).toContainText('reader');

  await page.getByRole('button', { name: 'API-ключи' }).click();
  await page.getByRole('button', { name: 'Создать ключ' }).first().click();
  await dialog(page).getByLabel('Название').fill('Сайт');
  await dialog(page).getByLabel('Разрешённые сайты').fill('https://example.kz');
  await dialog(page).getByRole('button', { name: 'Создать ключ' }).click();
  await expect(dialog(page)).toContainText('jmk_');
  await dialog(page).getByRole('button', { name: 'Ключ сохранён' }).click();
  await expect(page.locator('.table')).toContainText('Сайт');
  await expect(page.locator('.admin')).not.toContainText(/jmk_\S{20}/);
  await page.getByRole('button', { name: 'Отозвать: Сайт' }).click();
  await dialog(page).getByRole('button', { name: 'Отозвать' }).click();
  await expect(page.locator('.admin').getByText('Ключей пока нет')).toBeVisible();

  await page.getByRole('button', { name: 'Журнал' }).click();
  await expect(page.locator('.table')).toContainText('Создан пользователь');
  await expect(page.locator('.table')).toContainText('Отозван API-ключ');

  const reader = await (await browser.newContext({ locale: 'ru-RU' })).newPage();
  await signIn(reader, 'reader', viewer);
  await reader.locator('#account').click();
  await expect(account(reader).getByRole('button', { name: 'Выйти' })).toBeVisible();
  await expect(account(reader).getByRole('button', { name: 'Управление' })).toBeHidden();
  await reader.goto('/#admin=users');
  await expect(reader.getByText('Раздел для администраторов')).toBeVisible();
  await reader.context().close();
});
