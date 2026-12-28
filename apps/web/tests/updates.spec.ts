import { expect, type Page, test } from '@playwright/test';
import { Fake, fakeSource, fakeVersion } from './fake';
import { look, THEMES } from './look';

const block = (p: Page, name: string) => p.getByRole('region', { name, exact: true });
const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const GB = 1024 ** 3;

const REPO = (o: object = {}) => ({
  configured: true, url: 'http://10.0.0.5:8080', checked: '2026-12-23T08:55:00Z', error: null,
  packages: [
    { file: 'layers-261223.jmp', kind: 'layers', id: 'l2', version: '261223', base: '261222', bytes: 4_200_000, packed: '2026-12-23T03:00:00Z', region: 'kazakhstan', layers: ['usgs-earthquakes', 'metar'], sources: [], state: 'new' },
    { file: 'kazakhstan-270201.jmp', kind: 'map', id: 'kazakhstan', version: '270201', base: '270105', bytes: 0.2 * GB, packed: '2026-12-20T03:00:00Z', region: 'kazakhstan', layers: [], sources: [], names: { ru: 'Казахстан', kk: 'Қазақстан', en: 'Kazakhstan' }, state: 'needs_base' },
    { file: 'layers-261201.jmp', kind: 'layers', id: 'l1', version: '261201', base: null, bytes: 4_000_000, packed: '2026-12-01T03:00:00Z', region: null, layers: ['metar'], sources: [], state: 'installed' },
  ],
  ...o,
});
const HISTORY = [
  { id: 2, time: '2026-12-22T10:00:00Z', kind: 'layers', action: 'install', target: 'usgs-earthquakes', version: 9, previous: 8, actor: 'owner', package: 'layers-261222.jmp', older: false, ok: true, error: null },
  { id: 1, time: '2026-12-21T10:00:00Z', kind: 'map', action: 'install', target: 'kazakhstan', version: '261221', previous: null, actor: null, package: 'k.jmp', older: true, ok: false, error: 'no_space' },
];
const layer = (o: object = {}) => ({ source: 'usgs-earthquakes', names: { ru: 'Землетрясения USGS', kk: 'Жер сілкіністері', en: 'Earthquakes' }, installed: 9, incoming: 10, base: 9, added: 12, changed: 3, removed: 1, objects: 135, older: false, error: null, ...o });
/** A package of layers with what the server tells about it. */
function addLayers(fake: Fake, file: string, o: { layers?: object[]; info?: object; [k: string]: unknown } = {}) {
  const { info: more, ...rest } = o;
  fake.addPackage(file, { info: { kind: 'layers', packed: '2026-12-23T03:00:00Z', obtained: '2026-12-23T02:50:00Z', region: 'kazakhstan', layers: [{ source: 'usgs-earthquakes', version: 10, base: 9, objects: 135 }], ...more } });
  const { info } = fake.packages.at(-1)!;
  fake.previews[file] = { info, installable: true, error: null, older: false, disk: { need: 5_000_000, free: 120 * GB }, layers: [layer()], map: null, ...rest };
}

async function open(page: Page, fake: Fake) {
  await fake.install(page);
  await page.goto('/#admin=updates');
  await expect(block(page, 'Доверенные ключи')).toBeVisible();
}

test('air-gapped without a repository: what to do instead of buttons', async ({ page }) => {
  await open(page, new Fake());
  const updates = block(page, 'Доступные обновления');
  await expect(updates).toContainText('перенесите файл .jmp сюда');
  await expect(updates.getByRole('button')).toHaveCount(0);
  await expect(page.locator('.summary')).toContainText('Без интернета');
});

test('from the repository: download, look, install', async ({ page }) => {
  const fake = new Fake();
  fake.mode = 'on-premise';
  fake.updates = REPO();
  await open(page, fake);
  const updates = block(page, 'Доступные обновления');
  await expect(updates).toContainText('http://10.0.0.5:8080');
  await expect(updates.getByRole('button', { name: 'Загрузить: kazakhstan-270201.jmp' })).toBeDisabled();
  await expect(updates).toContainText('Сначала установите версию 270105');
  await updates.getByRole('button', { name: 'Загрузить: layers-261223.jmp' }).click();
  await expect(page.getByText('layers-261223.jmp загружен. Посмотрите')).toBeVisible();
  addLayers(fake, 'layers-261223.jmp');
  await updates.getByRole('button', { name: 'Просмотреть: layers-261223.jmp' }).click();
  await expect(dialog(page)).toContainText('добавится 12, изменится 3, удалится 1');
  await dialog(page).getByRole('button', { name: 'Установить' }).click();
  await expect(dialog(page)).toHaveCount(0);
  expect(fake.log).toEqual(['POST jobs {"kind":"download","package":"layers-261223.jmp"}', 'POST jobs {"kind":"install","file":"layers-261223.jmp"}']);
});

test('a repository that cannot be trusted says so', async ({ page }) => {
  const fake = new Fake();
  fake.updates = REPO({ error: 'catalog_older', packages: [] });
  await open(page, fake);
  await expect(block(page, 'Доступные обновления').getByRole('alert')).toContainText('старее того, что сервер уже видел');
});

test('a closed repository asks for a token and takes it', async ({ page }) => {
  const fake = new Fake();
  fake.mode = 'on-premise';
  fake.updates = REPO({ error: 'token_needed', packages: [], token: false });
  await open(page, fake);
  const updates = block(page, 'Доступные обновления');
  await expect(updates.getByRole('alert')).toContainText('нужен токен');
  await updates.getByRole('button', { name: 'Ввести токен' }).click();
  await dialog(page).getByLabel('Токен чтения', { exact: true }).fill(' jmh_abc ');
  await look(page, 'upd-token');
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(updates).toContainText('хранится зашифрованным');
  expect(fake.token).toBe('jmh_abc');
  await expect(updates.getByRole('alert')).toHaveCount(0);
  await look(page, 'upd-token-set');
  await page.setViewportSize({ width: 390, height: 844 });
  await look(page, 'upd-token-set');
  await updates.getByRole('button', { name: 'Удалить токен' }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(updates).toContainText('не введён');
  expect(fake.token).toBeNull();
});

test('an older package needs a deliberate yes', async ({ page }) => {
  const fake = new Fake();
  addLayers(fake, 'old.jmp', { installable: false, older: true, error: 'older', layers: [layer({ incoming: 7, older: true })] });
  await open(page, fake);
  await block(page, 'Пакеты').getByRole('button', { name: 'Просмотреть: old.jmp' }).click();
  await expect(dialog(page)).toContainText('Новые данные сменятся старыми');
  const install = dialog(page).getByRole('button', { name: 'Установить' });
  await expect(install).toBeDisabled();
  await dialog(page).getByRole('switch', { name: 'Всё равно установить старую версию' }).click();
  await install.click();
  await expect.poll(() => fake.log).toEqual(['POST jobs {"kind":"install","file":"old.jmp","allow_older":true}']);
});

test('layers of one area take the place of the whole layer, and it is said', async ({ page }) => {
  const fake = new Fake();
  addLayers(fake, 'part.jmp', { info: { region: 'Алматы облысы', bbox: [73, 42, 81, 47] }, layers: [layer({ base: null, removed: 80 })] });
  addLayers(fake, 'add.jmp', { info: { region: 'Алматы облысы', bbox: [73, 42, 81, 47] } });
  await open(page, fake);
  await block(page, 'Пакеты').getByRole('button', { name: 'Просмотреть: part.jmp' }).click();
  await expect(dialog(page)).toContainText('В пакете только Алматы облысы');
  await expect(dialog(page)).toContainText('Объекты за пределами этой области исчезнут');
  await page.keyboard.press('Escape');
  await block(page, 'Пакеты').getByRole('button', { name: 'Просмотреть: add.jmp' }).click();
  await expect(dialog(page)).toContainText('Что изменится');
  await expect(dialog(page)).not.toContainText('исчезнут');
});

test('pictures in a package and among the layers are tiles', async ({ page }) => {
  const fake = new Fake();
  fake.sources = [fakeSource('snow', 'Снежный покров', { current: fakeVersion(9, 72, true) }, { shape: 'raster' })];
  addLayers(fake, 'snow.jmp', { layers: [layer({ source: 'snow', added: 2, changed: 70, removed: 0 })] });
  await open(page, fake);
  await expect(block(page, 'Слои и их актуальность')).toContainText(/72\sтайла/);
  await block(page, 'Пакеты').getByRole('button', { name: 'Просмотреть: snow.jmp' }).click();
  await expect(dialog(page)).toContainText(/добавится 2\sтайла, изменится 70\sтайлов, удалится 0\sтайлов/);
});

test('a package with a source of its own tells who will see it', async ({ page }) => {
  const fake = new Fake();
  const own = { installed: null, base: null };
  addLayers(fake, 'own.jmp', { layers: [layer({ ...own, source: 'gps', names: { ru: 'Автобусы' }, new: true, access: { role: 'viewer', users: null } }), layer({ ...own, access: null, new: false })] });
  await open(page, fake);
  await block(page, 'Пакеты').getByRole('button', { name: 'Просмотреть: own.jmp' }).click();
  await expect(dialog(page).getByRole('listitem').filter({ hasText: 'Автобусы' })).toContainText('Кто увидит новый слой: только сотрудники');
  await expect(dialog(page).getByText('Кто увидит новый слой')).toHaveCount(1);
});

test('what stops an installation leaves no button for it', async ({ page }) => {
  const fake = new Fake();
  addLayers(fake, 'base.jmp', { installable: false, layers: [layer({ error: 'wrong_base' })] });
  addLayers(fake, 'taken.jmp', { installable: false, error: 'id_taken', layers: [layer({ error: 'id_taken' })] });
  addLayers(fake, 'big.jmp', { disk: { need: 500 * GB, free: GB } });
  await open(page, fake);
  for (const [file, text] of [['base.jmp', 'Возьмите полный пакет'], ['taken.jmp', 'сначала удалите свой источник'], ['big.jmp', 'Не хватает места на диске']] as const) {
    await block(page, 'Пакеты').getByRole('button', { name: `Просмотреть: ${file}` }).click();
    await expect(dialog(page).getByRole('alert')).toContainText(text);
    await expect(dialog(page).getByRole('button', { name: 'Установить' })).toHaveCount(0);
    await page.keyboard.press('Escape');
  }
});

test('layers with their state, and the history', async ({ page }) => {
  const fake = new Fake();
  fake.history = HISTORY;
  await open(page, fake);
  const layers = block(page, 'Слои и их актуальность');
  await expect(layers.getByRole('row').filter({ hasText: 'Датчики воздуха' })).toContainText('Устарело');
  const history = block(page, 'Журнал установок');
  await expect(history).toContainText('8 → 9');
  await expect(history).toContainText('старее прежней');
  await expect(history).toContainText('Не хватает места на диске');
  await layers.getByRole('button', { name: 'Версии: Датчики воздуха' }).click();
  await expect(page.getByRole('heading', { name: 'Датчики воздуха' })).toBeVisible();
});

test('trusted keys: the fingerprint first, then the password', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake);
  const trust = block(page, 'Доверенные ключи');
  await trust.getByRole('button', { name: 'Добавить ключ' }).click();
  await dialog(page).getByLabel('Открытый ключ').fill('nonsense');
  await dialog(page).getByRole('button', { name: 'Показать отпечаток' }).click();
  await expect(dialog(page).getByRole('alert')).toContainText('Это не открытый ключ');
  await dialog(page).getByLabel('Открытый ключ').fill('jmaps Аким AAAA');
  await dialog(page).getByRole('button', { name: 'Показать отпечаток' }).click();
  await expect(dialog(page)).toContainText('aa11 bb22 cc33 dd44');
  await dialog(page).getByLabel('Текущий пароль').fill('wrong');
  await dialog(page).getByRole('button', { name: 'Доверять' }).click();
  await expect(dialog(page).getByRole('alert')).toHaveText('Пароль не подходит');
  await dialog(page).getByLabel('Текущий пароль').fill('correct horse battery');
  await dialog(page).getByRole('button', { name: 'Доверять' }).click();
  await expect(trust).toContainText('aa11 bb22 cc33 dd44');
  await trust.getByRole('button', { name: 'Удалить: Аким' }).click();
  await dialog(page).getByLabel('Текущий пароль').fill('correct horse battery');
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(trust).not.toContainText('aa11 bb22 cc33 dd44');
});

test('an administrator who is not an owner sees the keys only', async ({ page }) => {
  const fake = new Fake();
  fake.user = { ...fake.user, role: 'admin' };
  await open(page, fake);
  const trust = block(page, 'Доверенные ключи');
  await expect(trust).toContainText('Менять список может владелец');
  for (const b of await trust.getByRole('button').all()) await expect(b).toBeDisabled();
});

for (const theme of THEMES)
  for (const [w, h] of [[390, 844], [820, 1180], [1440, 900]] as const)
    test(`look: ${theme}, ${w} px`, async ({ browser }) => {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width: w, height: h }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      const fake = new Fake();
      fake.mode = 'on-premise';
      fake.updates = REPO();
      fake.history = HISTORY;
      addLayers(fake, 'old.jmp', { installable: false, older: true, layers: [layer({ incoming: 7, older: true })] });
      await open(page, fake);
      await look(page, 'upd-top');
      for (const [name, shot] of [['Слои и их актуальность', 'upd-layers'], ['Журнал установок', 'upd-end']] as const) {
        await block(page, name).evaluate((e) => e.scrollIntoView());
        await look(page, shot);
      }
      await block(page, 'Пакеты').getByRole('button', { name: 'Просмотреть: old.jmp' }).click();
      await expect(dialog(page)).toContainText('старше');
      await look(page, 'upd-preview');
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Добавить ключ' }).click();
      await dialog(page).getByLabel('Открытый ключ').fill('jmaps Аким AAAA');
      await dialog(page).getByRole('button', { name: 'Показать отпечаток' }).click();
      await expect(dialog(page)).toContainText('aa11');
      await look(page, 'upd-key');
      await context.close();
    });

for (const locale of ['kk-KZ', 'en-GB'])
  test(`look on a phone: ${locale}`, async ({ browser }) => {
    const context = await browser.newContext({ colorScheme: 'light', viewport: { width: 390, height: 3600 }, locale, reducedMotion: 'reduce' });
    const page = await context.newPage();
    const fake = new Fake();
    fake.updates = REPO();
    fake.history = HISTORY;
    await fake.install(page);
    await page.goto('/#admin=updates');
    await expect(page.locator('#dc-trust')).toBeVisible();
    await expect(page.locator('.admin .jm-skeleton')).toHaveCount(0);
    await look(page, `upd-${locale}`);
    await context.close();
  });
