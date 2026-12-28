/* The platform functions against a real server, nothing invented. Needs a server started for the
 * test with an own copy of the data (not the one of account.spec.ts): PLATFORM_TOKEN is its one-time token, DATASET the version that is
 * open, OTHER_VERSION another one on its disk that may be DELETED at the end. Without them: skipped.
 * For the Data Center the server signs packages and accepts its own: `jmaps package keygen --name Server STATE/package.key`,
 * then `jmaps package trust --state-dir STATE STATE/package.key.pub`. PACKAGE is signed with another key. */
import { createHmac } from 'node:crypto';
import { expect, type Page, test } from '@playwright/test';

const TOKEN = process.env.PLATFORM_TOKEN;
const DATASET = process.env.DATASET;
const OTHER = process.env.OTHER_VERSION;
test.describe.configure({ mode: 'serial' });
test.skip(!TOKEN, 'needs a fresh server: PLATFORM_TOKEN');

const AT = '#at=43.2389,76.9455,14';
const OWNER = { login: 'owner', password: 'correct horse battery' };
const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const block = (p: Page, name: string) => p.getByRole('region', { name, exact: true });

/** RFC 6238, written here on its own to check the server and the shown secret together. */
function totp(secret: string, at = Date.now()) {
  const abc = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  const bits = [...secret.replace(/\s|=/g, '')].map((c) => abc.indexOf(c).toString(2).padStart(5, '0')).join('');
  const key = Buffer.from(bits.match(/.{8}/g)!.map((b) => parseInt(b, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(at / 30_000)));
  const h = createHmac('sha1', key).update(counter).digest();
  const o = h[19]! & 15;
  return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0');
}

async function signIn(page: Page, code?: string, who = OWNER) {
  await page.goto(`/${AT}`);
  await page.locator('#account').click();
  await dialog(page).getByLabel('Логин').fill(who.login);
  await dialog(page).getByLabel('Пароль', { exact: true }).fill(who.password);
  await page.keyboard.press('Enter');
  if (code) {
    await dialog(page).getByLabel('Код подтверждения').fill(code);
    await page.keyboard.press('Enter');
  }
  await expect(dialog(page)).toBeHidden();
}

let secret = '';
let codes: string[] = [];

test('second factor: turned on with a real code', async ({ page, request, baseURL }) => {
  const r = await request.post('/api/v1/auth/setup', { headers: { origin: new URL(baseURL!).origin }, data: { token: TOKEN, organization: 'Проверка', login: OWNER.login, name: 'Владелец', password: OWNER.password } });
  expect(r.ok(), await r.text()).toBe(true);
  await signIn(page);
  await page.locator('#account').click();
  await page.locator('#account-menu').getByRole('button', { name: 'Вход с кодом' }).click();
  await dialog(page).getByLabel('Текущий пароль').fill(OWNER.password);
  await dialog(page).getByRole('button', { name: 'Продолжить' }).click();
  await expect(dialog(page).getByRole('img', { name: 'QR-код для приложения' })).toBeVisible();
  secret = (await dialog(page).locator('.secret').innerText()).replace(/\s/g, '');
  await dialog(page).getByLabel('Код из приложения').fill('000000');
  await dialog(page).getByRole('button', { name: 'Подтвердить и включить' }).click();
  await expect(dialog(page)).toContainText('Код не подходит');
  await dialog(page).getByLabel('Код из приложения').fill(totp(secret));
  await dialog(page).getByRole('button', { name: 'Подтвердить и включить' }).click();
  await expect(dialog(page)).toContainText('Сохраните запасные коды');
  codes = await dialog(page).getByRole('listitem').allInnerTexts();
  expect(codes.length).toBeGreaterThan(5);
  await dialog(page).getByRole('button', { name: 'Коды сохранены' }).click();
});

test('second factor: a recovery code lets in once, then it is turned off', async ({ page }) => {
  await signIn(page, codes[0]);
  await page.locator('#account').click();
  await page.locator('#account-menu').getByRole('button', { name: 'Вход с кодом' }).click();
  await dialog(page).getByLabel('Текущий пароль').fill(OWNER.password);
  await dialog(page).getByLabel('Код подтверждения').fill(codes[0]!);
  await dialog(page).getByRole('button', { name: 'Отключить' }).click();
  await expect(dialog(page)).toContainText('Код не подходит');
  await dialog(page).getByLabel('Код подтверждения').fill(codes[1]!);
  await dialog(page).getByRole('button', { name: 'Отключить' }).click();
  await expect(page.getByText('Вход с кодом отключён')).toBeVisible();
});

test('a layer only for editors is not listed for a reader', async ({ page, browser, request, baseURL }) => {
  await signIn(page);
  await page.goto('/#admin=users');
  await page.getByRole('button', { name: 'Добавить пользователя' }).first().click();
  await dialog(page).getByLabel('Логин').fill('reader');
  await dialog(page).getByLabel('Имя').fill('Читатель');
  await dialog(page).getByLabel('Начальный пароль').fill('correct horse reader');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('row').filter({ hasText: 'reader' })).toBeVisible();

  await page.goto(`/${AT}&p=places`);
  await page.locator('#sheet input[type=file]').setInputFiles({ name: 'Склады.geojson', mimeType: 'application/geo+json', buffer: Buffer.from(JSON.stringify({ type: 'FeatureCollection', features: [{ type: 'Feature', properties: { name: 'А' }, geometry: { type: 'Point', coordinates: [76.94, 43.24] } }] })) });
  await expect(page.locator('#sheet .layer')).toContainText('Склады');

  const origin = new URL(baseURL!).origin;
  const layers = async () => {
    const c = await browser.newContext({ baseURL });
    await c.request.post('/api/v1/auth/login', { headers: { origin }, data: { login: 'reader', password: 'correct horse reader' } });
    const list = await (await c.request.get('/api/v1/layers')).json();
    await c.close();
    return list.map((x: { name: string }) => x.name);
  };
  expect(await layers()).toEqual(['Склады']);
  await page.locator('#sheet').getByRole('button', { name: 'Кому виден' }).click();
  await dialog(page).getByRole('combobox', { name: 'Кому виден' }).click();
  await page.getByRole('option', { name: 'Редакторам и администраторам' }).click();
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page)).toBeHidden();
  expect(await layers()).toEqual([]);
  expect((await request.get('/api/v1/layers')).status()).toBe(401);
});

test('a person of the directory: no password change here, access can be closed', async ({ page, browser, baseURL }) => {
  const { LDAP_LOGIN: login, LDAP_PASSWORD: password } = process.env;
  test.skip(!login || !password, 'needs a server with --ldap-config: LDAP_LOGIN and LDAP_PASSWORD');
  await signIn(page, undefined, { login: login!, password: password! });
  await page.locator('#account').click();
  await expect(page.locator('#account-menu').getByRole('button', { name: 'Вход с кодом' })).toBeVisible();
  await expect(page.locator('#account-menu').getByRole('button', { name: 'Сменить пароль' })).toHaveCount(0);

  const admin = await (await browser.newContext({ baseURL, locale: 'ru-RU' })).newPage();
  await signIn(admin);
  await admin.goto('/#admin=users');
  const row = admin.getByRole('row').filter({ hasText: login! });
  await expect(row).toContainText('каталог');
  await row.getByRole('button', { name: /^Изменить/ }).click();
  await expect(dialog(admin)).toContainText('Запись из каталога организации');
  await dialog(admin).getByRole('switch', { name: 'Доступ закрыт' }).click();
  await dialog(admin).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(admin)).toBeHidden();
  expect((await page.request.get('/api/v1/auth/me')).status()).toBe(401);
  await admin.context().close();
});

test('the own password is changed in the account menu only', async ({ page }) => {
  await signIn(page);
  await page.goto('/#admin=users');
  await page.getByRole('button', { name: 'Изменить: Владелец' }).click();
  await expect(dialog(page)).toContainText('Свой пароль меняют в меню учётной записи');
  await expect(dialog(page).locator('input[type=password]')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await page.goto(`/${AT}`);
  await page.locator('#account').click();
  await page.locator('#account-menu').getByRole('button', { name: 'Сменить пароль' }).click();
  const next = 'another horse battery';
  const sent = page.waitForRequest((r) => r.url().endsWith('/auth/password') && r.method() === 'POST');
  await dialog(page).getByLabel('Текущий пароль').fill(OWNER.password);
  await dialog(page).getByLabel('Новый пароль').fill(next);
  await page.keyboard.press('Enter');
  await sent;
  await expect(dialog(page)).toBeHidden();
  OWNER.password = next;
});

test('coordinates typed in the usual notations open the point', async ({ page }) => {
  await page.goto(`/${AT}`);
  await page.locator('#search-input').fill('43°14′20″N 76°56′44″E');
  await expect(page.getByRole('option').first()).toContainText('Точка по координатам');
  await page.getByRole('option').first().click();
  await expect(page).toHaveURL(/here=43\.238\d*,76\.945\d*/);
});

test('Data Center: check, export, switching and back, deletion', async ({ page, request }) => {
  test.skip(!DATASET || !OTHER, 'needs DATASET and OTHER_VERSION');
  test.setTimeout(600_000);
  await signIn(page);
  await page.goto('/#admin=updates');
  const sets = block(page, 'Наборы на сервере');
  const jobs = block(page, 'Задания');
  const packages = block(page, 'Пакеты');
  const row = (v: string) => sets.getByRole('row').filter({ has: page.getByText(v, { exact: true }) });
  await expect(row(DATASET!)).toContainText('действует');

  await row(OTHER!).getByRole('button', { name: /^Проверить/ }).click();
  await expect(jobs.getByRole('listitem').filter({ hasText: 'Проверка' })).toContainText('Готово', { timeout: 200_000 });

  // The smallest part: a whole region would take minutes and gigabytes.
  await row(OTHER!).getByRole('button', { name: /^Сделать пакет/ }).click();
  const parts = dialog(page).getByRole('switch');
  for (const p of await parts.all()) if (!(await p.innerText()).startsWith('Поиск')) await p.click();
  await dialog(page).getByRole('button', { name: 'Сделать пакет' }).click();
  await expect(jobs.getByRole('listitem').filter({ hasText: 'Создание пакета' })).toContainText('Готово', { timeout: 300_000 });
  const pack = packages.getByRole('row').filter({ hasText: '.jmp' }).first();
  await expect(pack).toBeVisible();

  await row(OTHER!).getByRole('button', { name: /^(Включить|Вернуть)/ }).click();
  await dialog(page).getByRole('button', { name: /^(Включить|Вернуть)$/ }).click();
  await expect(row(OTHER!)).toContainText('действует');
  expect((await (await request.get('/api/v1/datasets')).json())[0].version).toBe(OTHER);
  await row(DATASET!).getByRole('button', { name: /^(Включить|Вернуть)/ }).click();
  await dialog(page).getByRole('button', { name: /^(Включить|Вернуть)$/ }).click();
  await expect(row(DATASET!)).toContainText('действует');

  await row(OTHER!).getByRole('button', { name: /^Удалить/ }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(row(OTHER!)).toHaveCount(0);

  // The deleted version comes back from the package, with the part that was packed.
  await pack.getByRole('button', { name: /^Просмотреть/ }).click();
  await expect(dialog(page)).toContainText('Что изменится');
  // Older than the version that is open: that takes a word of its own.
  const older = dialog(page).getByRole('switch', { name: 'Всё равно установить старую версию' });
  if (await older.isVisible()) await older.click();
  await dialog(page).getByRole('button', { name: 'Установить' }).click();
  await expect(row(OTHER!)).toBeVisible({ timeout: 300_000 });
  await row(OTHER!).getByRole('button', { name: /^Удалить/ }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(row(OTHER!)).toHaveCount(0);
  const file = (await pack.locator('code').innerText()).trim();
  await pack.getByRole('button', { name: /^Удалить/ }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(packages.getByText(file)).toHaveCount(0);
});

test('Data Center: a file is uploaded, the page is closed half-way, the rest follows', async ({ page }) => {
  const path = process.env.PACKAGE;
  test.skip(!path, 'needs PACKAGE: a .jmp file over 12 MB signed with a key the server does not know');
  test.setTimeout(600_000);
  await signIn(page);
  await page.goto('/#admin=updates');
  const packages = block(page, 'Пакеты');
  let parts = 0;
  const offsets: string[] = [];
  page.on('request', (r) => r.method() === 'PUT' && offsets.push(new URL(r.url()).searchParams.get('offset')!));
  await page.route('**/data/uploads/*', (r) => (r.request().method() === 'PUT' && ++parts > 2 ? r.abort() : r.continue()));
  await packages.locator('input[type=file]').setInputFiles(path!);
  await expect(packages.getByText('Связь прервана, загрузка продолжится сама')).toBeVisible();
  page.on('dialog', (d) => d.accept());
  await page.reload();
  await page.unroute('**/data/uploads/*');
  await expect(packages.getByText('Загрузка не закончена.')).toBeVisible();
  offsets.length = 0;
  await packages.locator('input[type=file]').setInputFiles(path!);
  await expect(page.getByText(/\.jmp загружен/)).toBeVisible({ timeout: 300_000 });
  expect(offsets[0]).toBe(String(8 * 1024 * 1024));
  const pack = packages.getByRole('row').filter({ hasText: path!.split('/').at(-1)! });
  await expect(pack).toContainText('Неизвестная подпись');
  await expect(pack.getByRole('button', { name: /^Просмотреть/ })).toBeDisabled();
  await pack.getByRole('button', { name: /^Удалить/ }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(pack).toHaveCount(0);
});
