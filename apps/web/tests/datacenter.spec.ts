import { expect, type Page, test } from '@playwright/test';
import { Fake } from './fake';
import { look, SIZES, THEMES } from './look';

const MB = 1024 * 1024;
const block = (p: Page, name: string) => p.getByRole('region', { name, exact: true });
const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const jmp = (name: string, bytes: number) => ({ name, mimeType: 'application/octet-stream', buffer: Buffer.alloc(bytes) });

async function open(page: Page, fake: Fake) {
  await fake.install(page);
  await page.goto('/#admin=updates');
  await expect(page.getByRole('region', { name: 'Обновления', exact: true })).toBeVisible();
}

test('without the right to manage: says what to do, keeps the list', async ({ page }) => {
  const fake = new Fake();
  fake.manageable = false;
  await open(page, fake);
  await expect(page.getByText('Управление данными выключено')).toBeVisible();
  await expect(page.getByText('--manage-data')).toBeVisible();
  await expect(page.locator('.table')).toContainText('Казахстан');
});

test('versions: contents, rollback, deletion', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake);
  await expect(page.locator('.summary')).toContainText('Свободно 120 ГБ из 500 ГБ');
  await expect(page.locator('.summary')).toContainText('Без интернета');
  const sets = block(page, 'Наборы на сервере');
  const row = (v: string) => sets.getByRole('row').filter({ hasText: v });
  await expect(row('261221')).toContainText('действует');
  await expect(row('261221').getByRole('button', { name: /^Удалить/ })).toBeDisabled();

  await row('261221').getByRole('button', { name: /^Состав и лицензии/ }).click();
  await expect(dialog(page)).toContainText('© OpenStreetMap contributors');
  await expect(dialog(page)).toContainText('ODbL-1.0');
  await expect(dialog(page)).toContainText('Карточки объектов, GeoNames');
  await page.keyboard.press('Escape');

  await row('261101').getByRole('button', { name: /^Вернуть/ }).click();
  await expect(dialog(page)).toContainText('Вернуться к версии 261101?');
  await dialog(page).getByRole('button', { name: 'Вернуть' }).click();
  await expect(row('261101')).toContainText('действует');

  await row('261221').getByRole('button', { name: /^Удалить/ }).click();
  await expect(dialog(page)).toContainText('Освободится 1,7 ГБ');
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(row('261221')).toHaveCount(0);
  expect(fake.log).toEqual(['POST datasets/kazakhstan/261101/activate', 'DELETE datasets/kazakhstan/261221']);
});

test('a package: upload over a bad connection, installation, switching', async ({ page }) => {
  const fake = new Fake();
  // The second part never arrives; the third arrives, but its answer is lost.
  fake.onPut = (n) => (n === 2 ? 'cut' : n === 3 ? 'lost' : 'ok');
  await open(page, fake);
  const packages = block(page, 'Пакеты');
  await packages.locator('input[type=file]').setInputFiles(jmp('kazakhstan-270105.jmp', 14 * MB));
  await expect(packages.getByText('Связь прервана, загрузка продолжится сама')).toBeVisible();
  await expect(page.getByText('kazakhstan-270105.jmp загружен')).toBeVisible();
  expect(fake.puts).toEqual([0, 4 * MB, 4 * MB, 8 * MB, 12 * MB]);

  const row = packages.getByRole('row').filter({ hasText: 'kazakhstan-270105.jmp' });
  await expect(row).toContainText('Jafari Maps');
  await row.getByRole('button', { name: /^Просмотреть/ }).click();
  await expect(dialog(page)).toContainText('Подписан: Jafari Maps');
  await dialog(page).getByRole('button', { name: 'Установить' }).click();
  const jobs = block(page, 'Задания');
  const bar = jobs.getByRole('progressbar', { name: /Установка/ });
  await expect(bar).toHaveAttribute('aria-valuenow', /^[2-8]0$/);
  await jobs.getByRole('button', { name: /^Приостановить/ }).click();
  await expect(jobs).toContainText('Приостановлено');
  await jobs.getByRole('button', { name: /^Продолжить/ }).click();
  await expect(jobs).toContainText('Готово');
  await expect(page.getByText(/установлено\. Чтобы карта перешла/)).toBeVisible();
  await expect(row.getByRole('button', { name: /^Установлен:/ })).toBeDisabled();
  await expect(block(page, 'Наборы на сервере').getByRole('row').filter({ hasText: '270105' }).getByRole('button', { name: /^Включить/ })).toBeEnabled();
});

test('an upload left by another page goes on with the same file', async ({ page }) => {
  const fake = new Fake();
  fake.uploads = [{ id: 'up9', file: 'half.jmp', bytes: 10 * MB, offset: 8 * MB }];
  await open(page, fake);
  await expect(page.getByText('Загружено 8 МБ из 10 МБ. Загрузка не закончена.')).toBeVisible();
  await block(page, 'Пакеты').locator('input[type=file]').setInputFiles(jmp('half.jmp', 10 * MB));
  await expect(page.getByText('half.jmp загружен')).toBeVisible();
  expect(fake.puts).toEqual([8 * MB]);
});

test('packages that cannot be installed say why', async ({ page }) => {
  const fake = new Fake();
  fake.free = 5 * MB;
  fake.addPackage('broken.jmp', { error: 'bad_signature' });
  fake.addPackage('stranger.jmp', { info: { trusted_by: null } });
  fake.addPackage('update.jmp', { version: '270201', info: { needs: '270101' } });
  fake.jobs = [{ id: 'j9', kind: 'install', target: 'old.jmp', state: 'failed', done: 40, total: 100, error: 'no_space', created: '2026-12-23T08:00:00Z' }];
  await open(page, fake);
  const packages = block(page, 'Пакеты');
  const row = (s: string) => packages.getByRole('row').filter({ hasText: s });
  await expect(row('broken.jmp')).toContainText('Пакет изменили после подписи');
  await expect(row('stranger.jmp')).toContainText('Неизвестная подпись');
  await expect(row('update.jmp')).toContainText('Сначала установите версию 270101');
  for (const s of ['broken.jmp', 'stranger.jmp', 'update.jmp']) await expect(row(s).getByRole('button', { name: /^Просмотреть/ })).toBeDisabled();
  await expect(packages.getByText('jmaps package trust')).toBeVisible();
  await expect(block(page, 'Задания')).toContainText('Не хватает места на диске');

  const input = packages.locator('input[type=file]');
  await input.setInputFiles([jmp('photo.png', 10), jmp('карта (1).jmp', 10), jmp('big.jmp', 6 * MB), jmp('broken.jmp', 10)]);
  await expect(packages.getByRole('alert')).toContainText(['photo.png: это не пакет карты', 'карта (1).jmp: переименуйте файл', 'Не хватит места: нужно 6 МБ, свободно 5 МБ', 'Файл broken.jmp уже есть']);
  expect(fake.log).toEqual([]);
});

test('export: chosen parts and an addition to another version', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake);
  await block(page, 'Наборы на сервере').getByRole('row').filter({ hasText: '261221' }).getByRole('button', { name: /^Сделать пакет/ }).click();
  await dialog(page).getByRole('switch', { name: /^Маршруты/ }).click();
  await dialog(page).getByRole('combobox').click();
  await page.getByRole('option', { name: /261101/ }).click();
  await dialog(page).getByRole('button', { name: 'Сделать пакет' }).click();
  await expect(dialog(page)).toBeHidden();
  const body = JSON.parse(fake.log[0]!.replace('POST jobs ', ''));
  expect(body).toMatchObject({ kind: 'export', dataset: 'kazakhstan', version: '261221', base: '261101' });
  expect(body.files).not.toContain('graph.jgf');
  expect(body.files).toContain('fusion.json');
});

test('the connection breaks: the last state stays on the screen', async ({ page }) => {
  const fake = new Fake();
  fake.jobs = [{ id: 'j1', kind: 'verify', target: 'kazakhstan/261221', state: 'running', done: 1, total: 100, error: null, created: '2026-12-23T08:00:00Z' }];
  fake.step = 1;
  await open(page, fake);
  await expect(block(page, 'Задания')).toContainText('Выполняется');
  await page.context().setOffline(true);
  await page.route('**/api/v1/data/jobs', (r) => r.abort());
  await expect(page.getByText('показано последнее известное состояние')).toBeVisible();
  await expect(block(page, 'Наборы на сервере')).toContainText('261221');
});

for (const theme of THEMES)
  for (const [w, h] of SIZES)
    test(`look: ${theme}, ${w} px`, async ({ browser }) => {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width: w, height: h }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      const fake = new Fake();
      fake.step = 0;
      fake.addPackage('kazakhstan-270105.jmp');
      fake.addPackage('stranger.jmp', { info: { trusted_by: null } });
      fake.addPackage('broken.jmp', { error: 'package_damaged' });
      fake.uploads = [{ id: 'up9', file: 'half.jmp', bytes: 10 * MB, offset: 7 * MB }];
      fake.jobs = (['running', 'paused', 'done', 'failed'] as const).map((state, i) => ({ id: `j${i}`, kind: 'install', target: `p${i}.jmp`, state, done: 42, total: 100, error: state === 'failed' ? 'no_space' : null, created: `2026-12-23T0${9 - i}:00:00Z` }));
      await open(page, fake);
      await expect(page.locator('.progress')).toHaveCount(5);
      await look(page, 'dc-top');
      await block(page, 'Пакеты').scrollIntoViewIfNeeded();
      await page.locator('.jm-dialog--wide > .jm-dialog__body').evaluate((e) => (e.scrollTop = e.scrollHeight));
      await look(page, 'dc-bottom');
      await page.getByRole('button', { name: /^Сделать пакет.*261221/ }).click();
      await look(page, 'dc-export');
      await context.close();
    });

for (const locale of ['kk-KZ', 'en-GB'])
  test(`look on a phone: ${locale}`, async ({ browser }) => {
    const context = await browser.newContext({ colorScheme: 'light', viewport: { width: 390, height: 1900 }, locale, reducedMotion: 'reduce' });
    const page = await context.newPage();
    const fake = new Fake();
    fake.addPackage('stranger.jmp', { info: { trusted_by: null } });
    fake.jobs = [{ id: 'j', kind: 'install', target: 'p.jmp', state: 'failed', done: 42, total: 100, error: 'dataset_rejected', created: '2026-12-23T08:00:00Z' }];
    await fake.install(page);
    await page.goto('/#admin=updates');
    await expect(page.locator('.progress')).toHaveCount(1);
    await expect(page.locator('.admin')).not.toContainText('Наборы');
    await look(page, `dc-${locale}`);
    await context.close();
  });

test('administration is a window over the map', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const fake = new Fake();
  await fake.install(page);
  await page.goto('/#at=43.2389,76.9455,14');
  const win = page.getByRole('dialog', { name: 'Управление' });
  const menu = async () => {
    await page.locator('#account').click();
    await page.locator('#account-menu').getByRole('button', { name: 'Управление' }).click();
    await expect(win.getByRole('region', { name: 'Обновления', exact: true })).toBeVisible();
  };
  await menu();
  await expect(page.locator('#map')).toBeVisible();
  const box = (await win.boundingBox())!;
  await win.getByRole('button', { name: 'Журнал' }).click();
  await expect(win.getByRole('region', { name: 'Журнал' })).toBeVisible();
  expect(await win.boundingBox()).toEqual(box);
  await win.getByRole('button', { name: 'Обновления', exact: true }).click();

  // Escape takes away the upper window only.
  await win.getByRole('button', { name: /^Удалить.*261101/ }).click();
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  await expect(win).toBeVisible();
  // A file picker closed without a choice.
  await win.locator('input[type=file]').evaluate((e) => e.dispatchEvent(new Event('cancel', { bubbles: true })));
  await expect(win).toBeVisible();

  await page.keyboard.press('Escape');
  await expect(win).toHaveCount(0);
  await expect(page.locator('#account')).toBeFocused();
  expect(page.url()).toContain('at=43.2389,76.9455,14');

  await menu();
  await page.mouse.click(8, 300);
  await expect(win).toHaveCount(0);
  await menu();
  await win.getByRole('button', { name: 'Закрыть' }).click();
  await expect(win).toHaveCount(0);
});

test('nothing to show stands in the middle of the window', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const fake = new Fake();
  await fake.install(page);
  await page.route('**/api/v1/keys', (r) => r.fulfill({ json: [] }));
  await page.route('**/api/v1/audit*', (r) => r.fulfill({ json: [] }));
  for (const [tab, text] of [['keys', 'Ключей пока нет'], ['audit', 'Записей пока нет']] as const) {
    await page.goto('about:blank');
    await page.goto(`/#admin=${tab}`);
    const state = page.locator('.admin > .jm-state');
    await expect(state).toContainText(text);
    const [body, icon, title] = await Promise.all([page.locator('.jm-dialog--wide > .jm-dialog__body'), state.locator('svg'), state.locator('.jm-state__title')].map(async (l) => (await l.boundingBox())!));
    const middle = body!.x + body!.width / 2;
    expect(icon!.x + icon!.width / 2).toBeCloseTo(middle, -1);
    expect(title!.x + title!.width / 2).toBeCloseTo(middle, -1);
    expect(Math.abs(title!.y - (body!.y + body!.height / 2)), 'height').toBeLessThan(70);
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/empty-${tab}.png` });
  }
});
