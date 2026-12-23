/* Screens whose state a server gives only with special data or settings: a truck in the road graph,
 * objects of other sources, a directory of the organization. The map and the page are real, the
 * named answers are written here. Against a real server see platform.spec.ts. */
import { expect, type Page, test } from '@playwright/test';
import { Fake } from './fake';
import { look, SIZES, THEMES } from './look';

const AT = '#at=43.2389,76.9455,14';
const VIA = `${AT}&p=route&via=43.2380,76.9450;43.2600,76.9280`;
const sheet = (p: Page) => p.locator('#sheet');
const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const fail = (status: number, code: string) => ({ status, json: { error: { code, message: code } } });

async function withProfiles(page: Page, profiles: string[]) {
  const list = await (await page.request.get('/api/v1/datasets')).json();
  await page.route('**/api/v1/datasets', (r) => r.fulfill({ json: list.map((d: object) => ({ ...d, profiles })) }));
}
const withTruck = (page: Page) => withProfiles(page, ['car', 'truck', 'foot', 'bicycle']);

async function withCard(page: Page) {
  await page.route('**/api/v1/features/**', (r) =>
    r.fulfill({
      json: {
        id: 'o4611686018427387905', class: 'cafe', name: 'Кофейня', names: {}, position: [76.9455, 43.2389], bbox: null, address: null,
        attrs: { kind: 'amenity=cafe', phone: '+7 727 000 00 00', website: 'https://example.kz', source: 'overture', 'source:id': '08f2a1072b2d', 'source:confidence': '0.87', 'source:phone': 'geonames' },
      },
    }),
  );
}

test('truck: offered only where the graph has it', async ({ page }) => {
  await withProfiles(page, ['car', 'foot']);
  await page.goto(`/${VIA}&by=truck`);
  await expect(sheet(page).getByRole('radio', { name: 'Авто' })).toBeVisible();
  await expect(sheet(page).getByRole('radio', { name: 'Грузовик' })).toHaveCount(0);
  await expect(sheet(page)).toContainText('В этом наборе нет такого способа передвижения');
});

test('truck: sizes go into the request and the address; errors say what to do', async ({ page }) => {
  await withTruck(page);
  const asked: { profile: string; vehicle?: object }[] = [];
  let answer: ReturnType<typeof fail> | null = null;
  await page.route('**/api/v1/route?*', async (r) => {
    const body = r.request().postDataJSON();
    asked.push(body);
    if (answer) return r.fulfill(answer);
    const { vehicle: _, ...car } = body;
    return r.fulfill({ response: await r.fetch({ postData: { ...car, profile: 'car' } }) });
  });
  await page.goto(`/${VIA}`);
  await sheet(page).getByRole('radio', { name: 'Грузовик' }).click();
  await expect(sheet(page)).toContainText('Ограничения взяты из OpenStreetMap');
  await expect.poll(() => asked.at(-1)).toMatchObject({ profile: 'truck', vehicle: {} });

  const height = sheet(page).getByLabel('Высота, м');
  await expect(height).toHaveAttribute('placeholder', '4');
  await height.fill('3,8');
  await height.press('Enter');
  await sheet(page).getByRole('switch', { name: 'Опасный груз' }).click();
  await expect.poll(() => asked.at(-1)?.vehicle).toEqual({ height: 3.8, hazmat: true });
  expect(page.url()).toContain('truck=3.8,,,,,1');

  await height.fill('200');
  await height.press('Tab');
  await expect(sheet(page).getByText('От 0,01 до 20')).toBeVisible();
  await sheet(page).getByRole('button', { name: 'Типовой' }).click();
  await expect(height).toHaveValue('');

  for (const [status, code, text] of [[503, 'timeout', 'Маршрут считается слишком долго'], [404, 'no_route', 'Для грузовика с такими параметрами дороги нет'], [400, 'bad_vehicle', 'Проверьте параметры грузовика'], [404, 'no_profile', 'В этом наборе нет такого способа']] as const) {
    answer = fail(status, code);
    await sheet(page).getByRole('button', { name: 'Поменять направление' }).click();
    await expect(sheet(page)).toContainText(text);
  }
});

test('a typed coordinate opens the point, not an object card', async ({ page }) => {
  await page.route('**/api/v1/search?*', (r) =>
    r.fulfill({ json: { hits: [{ id: 'o0', class: 'coordinate', name: '43.238900, 76.945500', address: 'проспект Абая 10, Алматы', position: [76.9455, 43.2389], bbox: null, distance: null, score: 1 }] } }),
  );
  await page.goto(`/${AT}`);
  await page.locator('#search-input').fill('43°14′20″ 76°56′44″');
  const option = page.getByRole('option').first();
  await expect(option).toContainText('Точка по координатам, рядом: проспект Абая 10');
  await option.click();
  await expect(page).toHaveURL(/here=43\.2389,76\.9455/);
});

test('a postcode opens its area, not the card of some house', async ({ page }) => {
  await page.route('**/api/v1/search?*', (r) =>
    r.fulfill({ json: { hits: [{ id: 'w1', class: 'postcode', name: '050063', address: 'Алматы', position: [76.86, 43.22], bbox: null, distance: null, score: 1 }] } }),
  );
  await page.goto(`/${AT}`);
  await page.locator('#search-input').fill('050063');
  const option = page.getByRole('option').first();
  await expect(option).toContainText('Почтовый индекс, Алматы');
  await option.click();
  await expect(page).toHaveURL(/here=43\.22,76\.86/);
});

test('the card names the source quietly and shows no raw attributes', async ({ page }) => {
  await withCard(page);
  await page.goto(`/${AT}&o=o4611686018427387905`);
  await expect(sheet(page)).toContainText('Overture Maps');
  await expect(sheet(page)).toContainText('достоверность 87 %');
  await expect(sheet(page)).toContainText('по данным GeoNames');
  await expect(sheet(page)).not.toContainText('OpenStreetMap');
  await expect(sheet(page)).not.toContainText(/source:|amenity=/);
});

test('sign-in with a code: turning on, recovery codes, turning off', async ({ page }) => {
  const fake = new Fake();
  await fake.install(page);
  const secret = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP';
  await page.route('**/api/v1/auth/totp/*', (r) => {
    const body = r.request().postDataJSON();
    if (body.password === 'wrong') return r.fulfill(fail(400, 'wrong_password'));
    if (body.code && !['123456', 'ABCD-EFGH-IJKL-MNOP'].includes(body.code)) return r.fulfill(fail(400, 'totp_invalid'));
    if (r.request().url().endsWith('begin')) return r.fulfill({ json: { secret, uri: `otpauth://totp/Jafari%20Maps:owner?secret=${secret}&issuer=Jafari%20Maps` } });
    if (r.request().url().endsWith('confirm')) return r.fulfill({ json: { recovery_codes: Array.from({ length: 10 }, (_, i) => `ABCD-EFGH-IJKL-MNO${'PQRSTUVWXY'[i]}`) } });
    return r.fulfill({ status: 204 });
  });
  await page.goto(`/${AT}`);
  await page.locator('#account').click();
  await page.locator('#account-menu').getByRole('button', { name: 'Вход с кодом' }).click();
  await dialog(page).getByLabel('Текущий пароль').fill('wrong');
  await dialog(page).getByRole('button', { name: 'Продолжить' }).click();
  await expect(dialog(page)).toContainText('Пароль не подходит');
  await dialog(page).getByLabel('Текущий пароль').fill('right');
  await dialog(page).getByRole('button', { name: 'Продолжить' }).click();
  await expect(dialog(page).getByRole('img', { name: 'QR-код для приложения' })).toBeVisible();
  await expect(dialog(page)).toContainText('JBSW Y3DP');
  await dialog(page).getByLabel('Код из приложения').fill('000 000');
  await dialog(page).getByRole('button', { name: 'Подтвердить и включить' }).click();
  await expect(dialog(page)).toContainText('Код не подходит');
  await dialog(page).getByLabel('Код из приложения').fill('123 456');
  await dialog(page).getByRole('button', { name: 'Подтвердить и включить' }).click();
  await expect(dialog(page).getByRole('listitem')).toHaveCount(10);
  // Shown once: neither Escape nor a click beside takes them away.
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await page.mouse.click(5, 5);
  await expect(dialog(page)).toContainText('Сохраните запасные коды');
  await dialog(page).getByRole('button', { name: 'Коды сохранены' }).click();
  await expect(dialog(page)).toBeHidden();

  await page.locator('#account').click();
  await page.locator('#account-menu').getByRole('button', { name: 'Вход с кодом' }).click();
  await dialog(page).getByLabel('Текущий пароль').fill('right');
  await dialog(page).getByLabel('Код подтверждения').fill('123456');
  await dialog(page).getByRole('button', { name: 'Отключить' }).click();
  await expect(page.getByText('Вход с кодом отключён')).toBeVisible();
});

test('sign-in asks for the code only when the server does', async ({ page }) => {
  const fake = new Fake();
  fake.user = null;
  await fake.install(page);
  await page.route('**/api/v1/auth/login', (r) => {
    const { totp } = r.request().postDataJSON();
    if (!totp) return r.fulfill(fail(401, 'totp_required'));
    if (totp !== '123456') return r.fulfill(fail(401, 'totp_invalid'));
    return r.fulfill({ json: { user: { id: 'u1', login: 'owner', name: 'Владелец', role: 'owner', totp: true, origin: 'ldap' }, organization: { id: 'o1', name: 'Jafari' } } });
  });
  await page.goto(`/${AT}`);
  await page.locator('#account').click();
  await dialog(page).getByLabel('Логин').fill('owner');
  await dialog(page).getByLabel('Пароль', { exact: true }).fill('password');
  await page.keyboard.press('Enter');
  await expect(dialog(page).getByLabel('Код подтверждения')).toBeFocused();
  await page.keyboard.type('000000');
  await page.keyboard.press('Enter');
  await expect(dialog(page)).toContainText('Код не подходит');
  await dialog(page).getByLabel('Код подтверждения').fill('123456');
  await page.keyboard.press('Enter');
  await expect(dialog(page)).toBeHidden();
  // The directory keeps the password of its people.
  await page.locator('#account').click();
  await expect(page.locator('#account-menu').getByRole('button', { name: 'Вход с кодом' })).toBeVisible();
  await expect(page.locator('#account-menu').getByRole('button', { name: 'Сменить пароль' })).toHaveCount(0);
});

test('users: the directory and a lost phone', async ({ page }) => {
  const fake = new Fake();
  await fake.install(page);
  const patches: object[] = [];
  const row = (id: string, o: object) => ({ id, login: id, name: id, role: 'viewer', disabled: false, created: '2026-12-22T10:00:00Z', last_login: null, totp: false, origin: 'local', ...o });
  await page.route('**/api/v1/users', (r) => r.fulfill({ json: [row('aida', { totp: true }), row('boris', { origin: 'ldap' })] }));
  await page.route('**/api/v1/users/*', (r) => {
    patches.push(r.request().postDataJSON());
    return r.fulfill({ json: row('aida', {}) });
  });
  await page.goto('/#admin=users');
  await expect(page.getByRole('row').filter({ hasText: 'boris' })).toContainText('каталог');
  await page.getByRole('button', { name: 'Изменить: boris' }).click();
  await expect(dialog(page)).toContainText('Запись из каталога организации');
  await expect(dialog(page).getByLabel('Новый пароль')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Изменить: aida' }).click();
  await dialog(page).getByRole('switch', { name: 'Вход с кодом' }).click();
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page)).toBeHidden();
  expect(patches).toEqual([{ totp: false }]);
});

test('layer access: a role and a list of people', async ({ page }) => {
  const fake = new Fake();
  await fake.install(page);
  let access: object = { role: 'viewer', users: null };
  const layer = () => ({ id: 'l1', name: 'Склады', features: 12, bytes: 10, created: '2026-12-22T10:00:00Z', updated: '2026-12-22T10:00:00Z', access });
  await page.route('**/api/v1/layers', (r) => r.fulfill({ json: [layer()] }));
  await page.route('**/api/v1/layers/l1', (r) => {
    access = r.request().postDataJSON().access;
    return r.fulfill({ json: layer() });
  });
  const user = (id: string, name: string, role: string) => ({ id, login: id, name, role, disabled: false });
  await page.route('**/api/v1/users', (r) => r.fulfill({ json: [user('u1', 'Владелец', 'owner'), user('u2', 'Аида', 'editor'), user('u3', 'Борис', 'viewer')] }));
  await page.goto(`/${AT}&p=places`);
  await sheet(page).getByRole('button', { name: 'Кому виден' }).click();
  await dialog(page).getByRole('switch', { name: 'Только выбранным людям' }).click();
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page)).toContainText('Выберите хотя бы одного человека');
  await dialog(page).getByRole('switch', { name: 'Аида' }).click();
  await dialog(page).getByRole('combobox', { name: 'Кому виден' }).click();
  await page.getByRole('option', { name: 'Редакторам и администраторам' }).click();
  await expect(dialog(page).getByRole('switch', { name: 'Борис' })).toHaveCount(0);
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page)).toBeHidden();
  expect(access).toEqual({ role: 'editor', users: ['u2'] });
  await expect(sheet(page).locator('.layer')).toContainText('виден 1 человеку');
});

test('the mode of operation is told in "About"', async ({ page }) => {
  const fake = new Fake();
  await fake.install(page);
  await page.goto(`/${AT}&p=about`);
  await expect(sheet(page)).toContainText('Режим работы: без интернета');
});

for (const theme of THEMES)
  for (const [width, height] of SIZES)
    test(`look: ${theme}, ${width} px`, async ({ browser }) => {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width, height }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      const fake = new Fake();
      await fake.install(page);
      await withTruck(page);
      await withCard(page);
      await page.route('**/api/v1/route?*', (r) => r.fulfill(fail(404, 'no_route')));
      await page.route('**/api/v1/auth/totp/begin', (r) => r.fulfill({ json: { secret: 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP', uri: 'otpauth://totp/Jafari%20Maps:owner?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=Jafari%20Maps' } }));
      await page.route('**/api/v1/auth/totp/confirm', (r) => r.fulfill({ json: { recovery_codes: Array.from({ length: 10 }, (_, i) => `ABCD-EFGH-IJKL-MNO${'PQRSTUVWXY'[i]}`) } }));
      const row = (id: string, o: object) => ({ id, login: id, name: id, role: 'viewer', disabled: false, created: '2026-12-22T10:00:00Z', last_login: null, totp: true, origin: 'local', ...o });
      await page.route('**/api/v1/users', (r) => r.fulfill({ json: [row('u1', { name: 'Владелец', role: 'owner' }), row('aida', { role: 'editor' }), row('boris', { origin: 'ldap' })] }));
      await page.route('**/api/v1/layers', (r) => r.fulfill({ json: [{ id: 'l1', name: 'Склады', features: 12, bytes: 10, created: '2026-12-22T10:00:00Z', updated: '2026-12-22T10:00:00Z', access: { role: 'viewer', users: ['aida'] } }] }));

      await page.goto(`/${VIA}&by=truck`);
      await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
      await expect(sheet(page)).toContainText('Для грузовика с такими параметрами дороги нет');
      await look(page, 'truck');
      await page.evaluate((x) => (location.hash = x), `${AT}&o=o4611686018427387905`);
      await expect(sheet(page)).toContainText('достоверность');
      await look(page, 'source');
      await page.evaluate((x) => (location.hash = x), `${AT}&p=about`);
      await expect(sheet(page)).toContainText('Режим работы');
      await look(page, 'about');
      await page.evaluate((x) => (location.hash = x), `${AT}&p=places`);
      await sheet(page).getByRole('button', { name: 'Кому виден' }).click();
      await look(page, 'access');
      await page.keyboard.press('Escape');
      await page.evaluate((x) => (location.hash = x), '#admin=users');
      await page.getByRole('button', { name: 'Изменить: boris' }).click();
      await look(page, 'ldap');
      await page.keyboard.press('Escape');
      await page.evaluate((x) => (location.hash = x), AT);
      await page.locator('#account').click();
      await page.locator('#account-menu').getByRole('button', { name: 'Вход с кодом' }).click();
      await dialog(page).getByLabel('Текущий пароль').fill('x');
      await page.keyboard.press('Enter');
      await dialog(page).getByRole('img', { name: 'QR-код для приложения' }).waitFor();
      await look(page, 'qr');
      await dialog(page).getByLabel('Код из приложения').fill('123456');
      await page.keyboard.press('Enter');
      await dialog(page).getByRole('listitem').first().waitFor();
      await look(page, 'codes');
      await context.close();
    });
