import { expect, type Locator, type Page, test } from '@playwright/test';
import { Fake, fakeRun, fakeSource, fakeVersion, SOURCES } from './fake';
import { look, THEMES } from './look';

const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const shelf = (p: Page, name: string) => p.getByRole('region', { name: new RegExp(`^${name}`) });
const row = (p: Page, s: string) => p.getByRole('row').filter({ hasText: s });

async function open(page: Page, fake: Fake, hash = '#admin=sources') {
  await fake.install(page);
  await page.goto(`/${hash}`);
  await expect(page.locator('.summary')).toBeVisible();
}
/** A list closes when the page scrolls, and that event comes a frame after the scrolling itself. */
async function unfold(field: Locator) {
  await field.scrollIntoViewIfNeeded();
  await field.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await field.click();
}
const body = (fake: Fake, start: string) => JSON.parse(fake.log.findLast((x) => x.startsWith(start))!.slice(start.length));

test('the list: true sums, shelves, search and state', async ({ page }) => {
  const fake = new Fake();
  fake.mode = 'online';
  await open(page, fake);
  const sum = page.locator('.summary');
  await expect(sum).toContainText('Обновляются 2 из 6');
  await expect(sum).toContainText(/Объектов\s*1\s452/);
  await expect(sum).toContainText(/Отброшено повторов\s*5/);
  await expect(sum).toContainText(/Место на диске\s*2,5\sМБ/);
  await expect(shelf(page, 'Подключены').getByRole('row')).toHaveCount(4);
  await expect(row(page, 'Датчики воздуха')).toContainText('Источник ответил ошибкой 503.');
  await expect(shelf(page, 'Нужен ключ')).toContainText('Бесплатный ключ выдаёт NASA');
  await expect(shelf(page, 'Недоступны')).toContainText('Владелец отдаёт кадры только по договору');

  await page.getByLabel('Найти источник').fill('погод');
  await expect(row(page, 'Погода на аэродромах')).toBeVisible();
  await expect(page.locator('.table tbody tr')).toHaveCount(1);
  await page.getByLabel('Найти источник').fill('');
  await unfold(page.getByRole('combobox', { name: 'Состояние' }));
  await page.getByRole('option', { name: 'С ошибкой' }).click();
  await expect(page.locator('.table tbody tr')).toHaveCount(1);
  await page.getByLabel('Найти источник').fill('zzz');
  await expect(page.getByText('Ничего не нашлось')).toBeVisible();
  await page.getByRole('button', { name: 'Показать все' }).click();
  await expect(page.locator('.table tbody tr')).toHaveCount(6);
});

test('a source: schedule, run, stop, versions; the address keeps it', async ({ page }) => {
  const fake = new Fake();
  fake.mode = 'online';
  await open(page, fake);
  await row(page, 'Землетрясения USGS').getByRole('button', { name: /^Открыть/ }).click();
  await expect(page.getByRole('heading', { name: 'Землетрясения USGS' })).toBeFocused();
  expect(page.url()).toContain('src=usgs-earthquakes');
  const history = page.getByRole('region', { name: 'История обновлений' });
  await expect(history).toContainText('повторы: 4, вне области: 2');
  await expect(history).toContainText('Источник не ответил вовремя.');

  await unfold(page.getByRole('combobox', { name: 'Как часто' }));
  await expect(page.getByRole('option').first()).toHaveText('Раз в 5 мин');
  await page.getByRole('option', { name: 'Раз в 1 ч', exact: true }).click();
  await expect.poll(() => fake.log.at(-1)).toBe('PATCH sources/usgs-earthquakes {"every":3600}');
  await page.getByRole('switch', { name: 'Обновлять по расписанию' }).click();
  await expect(page.getByRole('switch', { name: 'Обновлять по расписанию' })).toHaveAttribute('aria-checked', 'false');

  await page.getByRole('button', { name: 'Обновить сейчас' }).click();
  await page.getByRole('button', { name: 'Остановить' }).click();
  await expect(page.getByRole('button', { name: 'Обновить сейчас' })).toBeEnabled();
  await page.getByRole('button', { name: 'Проверить подключение' }).click();
  await expect(page.getByText('Ответ за 412 мс')).toContainText('прочитано: 130 записей');
  await expect(page.getByText('43.2000, 76.9000')).toBeVisible();

  await page.getByRole('button', { name: 'Вернуть: 8' }).click();
  await expect(dialog(page)).toContainText('Вернуться к версии 8?');
  await dialog(page).getByRole('button', { name: 'Вернуть' }).click();
  await expect.poll(() => fake.log.at(-1)).toBe('POST sources/usgs-earthquakes/rollback {"version":8}');
  await expect(dialog(page)).toHaveCount(0);
  await expect(page.getByRole('link', { name: 'Скачать GeoJSON' })).toHaveAttribute('href', '/api/v1/sources/usgs-earthquakes/export');

  await page.goBack();
  await expect(shelf(page, 'Подключены')).toBeVisible();
});

test('back to an earlier version: the schedule would undo it, so it is offered to stop', async ({ page }) => {
  const fake = new Fake();
  fake.mode = 'online';
  await open(page, fake, '#admin=sources&src=usgs-earthquakes');
  const pause = dialog(page).getByRole('switch', { name: 'Заодно остановить обновление' });
  await page.getByRole('button', { name: 'Вернуть: 8' }).click();
  await pause.click();
  await expect(dialog(page)).toContainText('снова принесёт свежие данные');
  await dialog(page).getByRole('button', { name: 'Вернуть' }).click();
  await expect(dialog(page)).toHaveCount(0);
  expect(fake.log).toEqual(['POST sources/usgs-earthquakes/rollback {"version":8}']);
  await page.getByRole('button', { name: 'Вернуть: 7' }).click();
  await expect(pause).toHaveAttribute('aria-checked', 'true');
  await dialog(page).getByRole('button', { name: 'Вернуть' }).click();
  await expect(dialog(page)).toHaveCount(0);
  expect(fake.log.slice(1)).toEqual(['PATCH sources/usgs-earthquakes {"enabled":false}', 'POST sources/usgs-earthquakes/rollback {"version":7}']);
});

test('a version the check has not let in: why, and how to accept it', async ({ page }) => {
  const fake = new Fake();
  fake.sources = [fakeSource('registry', 'Реестр', { current: fakeVersion(4, 900, true), last_run: fakeRun(1, { state: 'rejected', error: 'sharp_drop', version: 5 }) }, { kind: 'reference' })];
  fake.versions = [fakeVersion(5, 300), fakeVersion(4, 900, true)];
  await open(page, fake, '#admin=sources&src=registry');
  await page.getByRole('button', { name: 'Принять версию', exact: true }).click();
  await expect(dialog(page)).toContainText('Объектов стало вдвое меньше прежнего');
  await expect(dialog(page).getByRole('switch')).toHaveCount(0);
  await look(page, 'src-accept');
  await dialog(page).getByRole('button', { name: 'Принять версию' }).click();
  await expect(dialog(page)).toHaveCount(0);
  expect(fake.log).toEqual(['POST sources/registry/rollback {"version":5}']);
});

test('a key goes in and never comes out', async ({ page }) => {
  const fake = new Fake();
  fake.mode = 'online';
  await open(page, fake, '#admin=sources&src=firms-fires');
  await expect(page.getByRole('button', { name: 'Обновить сейчас' })).toBeDisabled();
  await page.getByRole('button', { name: 'Ввести ключ' }).click();
  await dialog(page).getByLabel('Ключ доступа', { exact: true }).fill('s3cret-map-key');
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(page.getByText('Введён и хранится зашифрованным')).toBeVisible();
  expect(fake.log).toContain('PUT sources/firms-fires/key {"key":"s3cret-map-key"}');
  await expect(page.locator('body')).not.toContainText('s3cret');
  await page.getByRole('button', { name: 'Удалить ключ' }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(page.getByText('Не введён')).toBeVisible();
});

test('what the licence forbids is not offered, what cannot work has no buttons', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake, '#admin=sources&src=air-sensors');
  await expect(page.getByText('Лицензия не разрешает передавать эти данные')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Скачать GeoJSON' })).toHaveCount(0);
  await page.goto('/#admin=sources&src=road-cameras');
  await expect(page.getByText('Нужен договор или разрешение владельца данных')).toBeVisible();
  for (const name of ['Обновить сейчас', 'Проверить подключение', 'Изменить']) await expect(page.getByRole('button', { name })).toHaveCount(0);
  await page.goto('/#admin=sources&src=nowhere');
  await expect(page.getByText('Такого источника нет')).toBeVisible();
});

test('access: everyone, a role, chosen people', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake, '#admin=sources&src=usgs-earthquakes');
  await page.getByRole('button', { name: 'Изменить', exact: true }).click();
  await expect(dialog(page).getByRole('combobox')).toHaveText('Всем, кому видна карта');
  await expect(dialog(page).getByRole('switch')).toHaveCount(0);
  await dialog(page).getByRole('combobox').click();
  await page.getByRole('option', { name: 'Редакторам и администраторам' }).click();
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page)).toHaveCount(0);
  expect(fake.log).toEqual(['PATCH sources/usgs-earthquakes {"access":{"role":"editor","users":null}}']);
});

test('a new source by its address: the fields are recognized and tried', async ({ page }) => {
  const fake = new Fake();
  fake.mode = 'online';
  const fields = [['items.0.uid', '7'], ['pos.lat', '43.2'], ['pos.lng', '76.9'], ['title', 'Пост 1'], ['updated_at', '1766480000'], ['pm25', '18']].map(([path, sample]) => ({ path, sample }));
  fake.reports = [{ ok: false, error: 'bad_mapping', millis: 90, bytes: 900, read: 3, dropped: { no_geometry: 3 }, sample: [], fields, records: ['data.items'] }, { ...fake.reports[0], fields, records: ['data.items'] }];
  await open(page, fake);
  await page.getByRole('button', { name: 'Добавить', exact: true }).click();
  await dialog(page).getByRole('button', { name: /^Источник по адресу/ }).click();
  await dialog(page).getByLabel('Адрес данных').fill('http://api.example.kz/air.json');
  await dialog(page).getByRole('button', { name: 'Дальше' }).click();
  await expect(dialog(page).getByRole('alert')).toContainText('начинается с https://');
  await dialog(page).getByLabel('Адрес данных').fill('https://api.example.kz/air.json');
  await dialog(page).getByRole('button', { name: 'Дальше' }).click();
  await expect(dialog(page)).toContainText('Источник отвечает');
  await expect(dialog(page).getByRole('combobox', { name: 'Широта' })).toContainText('pos.lat: 43.2');
  await expect(dialog(page).getByRole('combobox', { name: 'Как записано время' })).toContainText('Секунды с 1970 года');
  await dialog(page).getByRole('switch', { name: /^pm25/ }).click();
  await dialog(page).getByRole('button', { name: 'Дальше' }).click();
  await dialog(page).getByLabel('Название, Русский').fill('Качество воздуха');
  await dialog(page).getByLabel('Чьи данные').fill('Акимат');
  await expect(dialog(page).getByRole('combobox', { name: 'Кто увидит' })).toHaveText('Только сотрудники');
  await dialog(page).getByRole('button', { name: 'Добавить' }).click();
  await expect(page.getByRole('heading', { name: 'Качество воздуха' })).toBeVisible();
  const { definition } = body(fake, 'POST sources ');
  expect(definition).toMatchObject({
    id: 'example-air', theme: 'example-air', names: { ru: 'Качество воздуха' }, readiness: 'ready', shape: 'point', request: { format: 'json', urls: ['https://api.example.kz/air.json'] },
    mapping: { records: 'data.items', lat: 'pos.lat', lon: 'pos.lng', name: { ru: 'title' }, observed: ['updated_at'], observed_format: 'unix', props: [{ id: 'pm25', path: 'pm25' }] },
    license: { attribution: 'Акимат', store: true, redistribute: false },
  });
  expect(fake.log.at(-1)).toBe('PATCH sources/example-air {"enabled":true}');
  await expect(page.locator('.settings')).toContainText('Только сотрудникам');
});

test('a file becomes a source; own ones can be deleted', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake);
  await page.getByRole('button', { name: 'Добавить', exact: true }).click();
  await dialog(page).getByRole('button', { name: /^Данные из файла/ }).click();
  await dialog(page).locator('input[type=file]').setInputFiles({ name: 'Склады.csv', mimeType: 'text/csv', buffer: Buffer.from('lat,lon\n43,76') });
  await expect(dialog(page).getByRole('combobox', { name: 'Формат' })).toHaveText('CSV');
  await dialog(page).getByLabel('Чьи данные').fill('ТОО «Склад»');
  await dialog(page).getByRole('button', { name: 'Загрузить' }).click();
  await expect(page.getByRole('heading', { name: 'Склады' })).toBeVisible();
  expect(new URLSearchParams(fake.log[0]!.split('?')[1]).get('format')).toBe('csv');
  await expect(page.getByRole('button', { name: 'Обновить сейчас' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Удалить источник' }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(row(page, 'Склады')).toHaveCount(0);
  await expect(shelf(page, 'Подключены')).toBeVisible();
});

test('new data is public only when it is said so, and a source says it is', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake);
  await page.getByRole('button', { name: 'Добавить', exact: true }).click();
  await dialog(page).getByRole('button', { name: /^Данные из файла/ }).click();
  await dialog(page).locator('input[type=file]').setInputFiles({ name: 'Склады.csv', mimeType: 'text/csv', buffer: Buffer.from('lat,lon\n43,76') });
  await dialog(page).getByLabel('Чьи данные').fill('ТОО «Склад»');
  await expect(dialog(page)).not.toContainText('станут публичными');
  await unfold(dialog(page).getByRole('combobox', { name: 'Кто увидит' }));
  await page.getByRole('option', { name: 'Все, кто видит карту' }).click();
  await expect(dialog(page)).toContainText('станут публичными');
  await look(page, 'src-public');
  await dialog(page).getByRole('button', { name: 'Загрузить' }).click();
  await expect(page.getByText('Данные публичны')).toBeVisible();
  expect(fake.log.at(-1)).toBe('PATCH sources/from-file {"access":null}');

  await page.getByRole('button', { name: 'Изменить', exact: true }).click();
  await dialog(page).getByRole('combobox').click();
  await page.getByRole('option', { name: 'Всей организации' }).click();
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(page.getByText('Данные публичны')).toHaveCount(0);
  await expect(page.locator('.settings')).toContainText('Только сотрудникам');
});

test('a layer over a closed source is told to be closed too', async ({ page }) => {
  const fake = new Fake();
  fake.themes = [{ id: 'theme-1', names: { ru: 'Машины' }, group: 'transport', color: '#35c99a', icon: 'map-pin', classes: [], source: 'own-gps', filter: {}, min_zoom: 0, access: null }];
  await open(page, fake);
  await expect(row(page, 'Машины')).toContainText('Редакторам и администраторам');
});

test('a source of one\'s own that hides a built-in one says so', async ({ page }) => {
  const fake = new Fake();
  fake.sources = [fakeSource('metar-weather', 'Наша погода', { builtin: false, hides_builtin: true })];
  await open(page, fake, '#admin=sources&src=metar-weather');
  await expect(page.getByText('Сейчас работает ваш, а встроенный скрыт')).toBeVisible();
});

test('a key left in the address: where to put it', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake);
  await page.getByRole('button', { name: 'Добавить', exact: true }).click();
  await dialog(page).getByRole('button', { name: /^Источник по адресу/ }).click();
  await dialog(page).getByLabel('Адрес данных').fill('https://api.example.kz/air.json?api_key=s3cret');
  await dialog(page).getByRole('button', { name: 'Дальше' }).click();
  await expect(dialog(page).getByRole('alert')).toContainText('Напишите на его месте {key}');
});

test('a thematic layer: from classes of the map, then from a source', async ({ page }) => {
  const fake = new Fake();
  await open(page, fake);
  await page.getByRole('button', { name: 'Добавить', exact: true }).click();
  await dialog(page).getByRole('button', { name: /^Тематический слой/ }).click();
  await dialog(page).getByLabel('Название, Русский').fill('Стоматологии');
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(dialog(page).getByRole('alert')).toHaveText('Выберите хотя бы один вид объектов');
  await dialog(page).getByRole('searchbox', { name: 'Виды объектов' }).fill('поликлин');
  await dialog(page).getByRole('switch').first().click();
  await dialog(page).getByLabel(/^Точный отбор по тегам/).fill('amenity=dentist');
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  const own = page.getByRole('region', { name: 'Свои тематические слои' });
  await expect(own).toContainText('Карта, 1 вид объектов');
  expect(body(fake, 'POST themes ')).toMatchObject({ names: { ru: 'Стоматологии' }, source: null, filter: { kind: ['amenity=dentist'] } });

  await own.getByRole('button', { name: 'Изменить: Стоматологии' }).click();
  await dialog(page).getByRole('radio', { name: 'Источник' }).click();
  await dialog(page).getByRole('button', { name: 'Сохранить' }).click();
  await expect(own).toContainText('Землетрясения USGS');
  expect(body(fake, 'PATCH themes/theme-1 ')).toMatchObject({ source: 'usgs-earthquakes', classes: [], filter: {} });
  await own.getByRole('button', { name: 'Удалить: Стоматологии' }).click();
  await dialog(page).getByRole('button', { name: 'Удалить' }).click();
  await expect(own).toHaveCount(0);
});

test('air-gapped: nothing leads outside, a package is named instead', async ({ page }) => {
  const fake = new Fake();
  fake.sources = SOURCES().map((s) => ({ ...s, blocked: (s.definition as { internal?: boolean }).internal ? null : 'air_gapped' }));
  await open(page, fake);
  await expect(shelf(page, 'Приходят пакетами').getByRole('row')).toHaveCount(3);
  await page.goto('/#admin=sources&src=firms-fires');
  await expect(page.getByText('Данные этого источника приносят пакетами')).toBeVisible();
  for (const name of ['Обновить сейчас', 'Проверить подключение', 'Ввести ключ']) await expect(page.getByRole('button', { name })).toHaveCount(0);
  await expect(page.getByRole('switch')).toHaveCount(0);
  await page.goto('/#admin=sources&src=own-gps');
  await expect(page.getByRole('button', { name: 'Обновить сейчас' })).toBeEnabled();
});

test('pictures are counted in tiles, and not among the objects', async ({ page }) => {
  const fake = new Fake();
  fake.sources = [
    fakeSource('quakes', 'Землетрясения', { current: fakeVersion(1, 5, true) }),
    fakeSource('snow', 'Снежный покров', { current: fakeVersion(9, 72, true), last_run: fakeRun(1) }, { shape: 'raster', theme: 'snow' }),
  ];
  fake.runs = [fakeRun(1, { read: 72, added: 1, changed: 71, removed: 0 })];
  fake.versions = [fakeVersion(9, 72, true), fakeVersion(8, 72)];
  await open(page, fake);
  await expect(page.locator('.summary')).toContainText(/Объектов\s*5(?!\d)/);
  await expect(row(page, 'Снежный покров')).toContainText(/72\sтайла/);
  await expect(row(page, 'Землетрясения')).not.toContainText('тайл');
  await page.goto('/#admin=sources&src=snow');
  await expect(page.locator('.summary')).toContainText(/Тайлы\s*72\sтайла/);
  await expect(page.getByRole('region', { name: 'История обновлений' })).toContainText(/71\sтайл(?!а)/);
  await page.getByRole('button', { name: 'Вернуть: 8' }).click();
  await expect(dialog(page)).toContainText(/В ней 72\sтайла, сверена/);
});

test('without the right to manage everything is seen and nothing is pressed', async ({ page }) => {
  const fake = new Fake();
  fake.manageable = false;
  await open(page, fake);
  await expect(page.getByText('--manage-data')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Добавить', exact: true })).toBeDisabled();
  await page.goto('/#admin=sources&src=usgs-earthquakes');
  for (const name of ['Обновить сейчас', 'Проверить подключение', 'Изменить', 'Вернуть: 8']) await expect(page.getByRole('button', { name, exact: true })).toBeDisabled();
  await expect(page.getByRole('switch')).toBeDisabled();
});

test('a server without the engine, and a broken connection', async ({ page }) => {
  const fake = new Fake();
  fake.sources = [];
  await open(page, fake);
  await expect(page.getByText('Движок данных на этом сервере выключен')).toBeVisible();
  fake.sources = [fakeSource('a', 'Быстрый', { current: fakeVersion(1, 5, true), last_run: fakeRun(1, { state: 'running', finished: null }) })];
  await page.reload();
  await expect(row(page, 'Быстрый')).toContainText('Обновляется');
  await page.route('**/api/v1/sources', (r) => r.abort());
  await expect(page.getByText('показано последнее известное состояние')).toBeVisible();
  await expect(row(page, 'Быстрый')).toBeVisible();
});

for (const theme of THEMES)
  for (const [w, h] of [[390, 844], [820, 1180], [1440, 900]] as const)
    test(`look: ${theme}, ${w} px`, async ({ browser }) => {
      const context = await browser.newContext({ colorScheme: theme, viewport: { width: w, height: h }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      const fake = new Fake();
      fake.mode = 'online';
      fake.themes = [{ id: 'theme-1', names: { ru: 'Стоматологии' }, group: 'services', color: '#35c99a', icon: 'map-pin', classes: ['clinic'], source: null, filter: {}, min_zoom: 0, access: null }];
      const scroll = (to: number) => page.locator('.jm-dialog--wide > .jm-dialog__body').evaluate((e, x) => (e.scrollTop = e.scrollHeight * x), to);
      await open(page, fake);
      await look(page, 'src-list');
      await scroll(1);
      await look(page, 'src-list-end');
      await page.goto('/#admin=sources&src=firms-fires');
      await expect(page.getByRole('heading', { name: 'Пожары NASA FIRMS' })).toBeVisible();
      await look(page, 'src-key');
      await page.goto('/#admin=sources&src=own-gps');
      await expect(page.getByRole('heading', { name: 'Служебный транспорт' })).toBeVisible();
      await page.getByRole('button', { name: 'Проверить подключение' }).click();
      await expect(page.getByText('Первые объекты')).toBeVisible();
      await look(page, 'src-page');
      await scroll(1);
      await look(page, 'src-page-end');
      await page.goto('/#admin=sources');
      await page.getByRole('button', { name: 'Добавить', exact: true }).click();
      await look(page, 'src-add');
      await dialog(page).getByRole('button', { name: /^Источник по адресу/ }).click();
      await look(page, 'src-address');
      fake.reports = [{ ...fake.reports[0], fields: ['id', 'lat', 'lon', 'name', 'speed', 'driver'].map((path) => ({ path, sample: '43.2' })) }];
      await dialog(page).getByLabel('Адрес данных').fill('https://api.example.kz/gps.json');
      await dialog(page).getByRole('button', { name: 'Дальше' }).click();
      await expect(dialog(page)).toContainText('Показывать в карточке');
      await look(page, 'src-fields');
      await dialog(page).getByRole('button', { name: 'Дальше' }).click();
      await look(page, 'src-about');
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Добавить', exact: true }).click();
      await dialog(page).getByRole('button', { name: /^Тематический слой/ }).click();
      await look(page, 'src-theme');
      await context.close();
    });

for (const locale of ['kk-KZ', 'en-GB'])
  test(`look on a phone: ${locale}`, async ({ browser }) => {
    const context = await browser.newContext({ colorScheme: 'light', viewport: { width: 390, height: 2200 }, locale, reducedMotion: 'reduce' });
    const page = await context.newPage();
    const fake = new Fake();
    await open(page, fake);
    await look(page, `src-list-${locale}`);
    await expect(page.locator('.admin')).not.toContainText('Источник');
    await page.goto('/#admin=sources&src=air-sensors');
    await expect(page.locator('.source__head h2')).toBeVisible();
    await look(page, `src-page-${locale}`);
    await expect(page.locator('.admin')).not.toContainText('источник');
    await context.close();
  });
