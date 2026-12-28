import { expect, type Page, test } from '@playwright/test';
import { Fake } from './fake';
import { look, SIZES, THEMES } from './look';

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const names = (ru: string) => ({ ru, kk: ru, en: ru });
const item = (id: string, name: string, o: object = {}) => ({
  id, kind: id.startsWith('map') ? 'map' : id.startsWith('terrain') ? 'terrain' : 'layer', names: names(name), bbox: [7, 43, 8, 44], bytes: 40 * MB, version: '261224', installed: null, update: null,
  license: 'ODbL-1.0 AND LicenseRef-NaturalEarth-PublicDomain', origin: 'repository', state: 'available', reason: null, busy: false, ...o,
});
const ITEMS = [
  item('map:kazakhstan', 'Казахстан', { state: 'update', installed: '261221', update: '270105', version: '270105', bytes: 300 * MB }),
  item('map:monaco', 'Монако'),
  item('terrain:monaco', 'Монако', { version: '2021', license: 'LicenseRef-Copernicus-WorldDEM-30' }),
  item('source:usgs-earthquakes', 'Землетрясения USGS', { bytes: null, version: null, origin: 'source', license: 'CC0-1.0' }),
  item('map:tuvalu', 'Тувалу', { state: 'unavailable', reason: 'needs_base' }),
  item('map:chad', 'Чад', { state: 'unavailable', reason: 'not_offered', origin: null, bytes: null, version: null }),
  item('source:city-cameras', 'Камеры города', { state: 'unavailable', reason: 'needs_agreement', origin: 'source', bytes: null, version: null }),
];
const PACKAGES = [
  { file: 'kazakhstan-270105.jmp', kind: 'map', id: 'kazakhstan', version: '270105', base: '261221', bytes: 300 * MB, packed: '2027-01-05T00:00:00Z', layers: [], sources: [], state: 'new' },
  { file: 'monaco-261224.jmp', kind: 'map', id: 'monaco', version: '261224', base: null, bytes: 40 * MB, packed: '2026-12-24T00:00:00Z', layers: [], sources: [], state: 'new' },
];

/** `/hub` with the order of the page kept; its filter is only written down: it is the server's. */
class Hub extends Fake {
  items = ITEMS;
  configured = true;
  asked: string[] = [];
  refuse: string | null = null;
  override async install(page: Page) {
    if (this.configured) this.updates = { configured: true, url: 'http://10.0.0.5:8080', checked: '2026-12-25T08:00:00Z', error: null, packages: PACKAGES };
    await super.install(page);
    await page.route(/\/api\/v1\/hub(\?.*)?$/, (r) => {
      const q = new URL(r.request().url()).searchParams;
      if (q.size) this.asked.push(q.toString());
      const word = q.get('q')?.toLowerCase() ?? '';
      const items = this.items.filter((i) => i.names.ru.toLowerCase().includes(word) && (!q.get('group') || i.kind === q.get('group')));
      return r.fulfill({ json: { items, repository: { configured: this.configured, checked: '2026-12-25T08:00:00Z', error: null }, disk: { total: 500 * GB, free: this.free, reserve: 64 * MB } } });
    });
    await page.route('**/api/v1/hub/install', (r) => {
      const { ids } = r.request().postDataJSON() as { ids: string[] };
      this.log.push(`install ${ids.join(' ')}`);
      if (this.refuse) return r.fulfill({ status: this.refuse === 'no_space' ? 507 : 409, json: { error: { code: this.refuse, message: this.refuse } } });
      const jobs = PACKAGES.filter((p) => ids.includes(`map:${p.id}`) || ids.includes(`terrain:${p.id}`)).map((p, n) => ({ id: `d${this.jobs.length + n}`, kind: 'download', target: p.file, state: n ? 'queued' : 'running', done: 30, total: 100, error: null, created: new Date().toISOString() }));
      this.jobs.push(...(jobs as never[]));
      return r.fulfill({ status: 202, json: { jobs, sources: [] } });
    });
  }
}
async function open(page: Page, fake: Hub) {
  await fake.install(page);
  await page.goto('/#admin=hub');
  await expect(page.getByRole('heading', { name: /^Пока недоступно/ })).toBeVisible();
}
const dialog = (p: Page) => p.locator('dialog:not(.jm-dialog--wide)');
const bar = (p: Page) => p.getByRole('region', { name: /^Выбрано/ });

test('choose several, see the total, install, cancel, try again', async ({ page }) => {
  const fake = new Hub();
  fake.step = 0;
  await open(page, fake);
  await page.getByRole('button', { name: 'Выбрать все: 3' }).click();
  // The heights are a file of the map: 40 MB, not 80.
  await expect(bar(page)).toContainText('Загрузить 40 МБ, на диске понадобится до 120 МБ, свободно 120 ГБ');
  await page.getByRole('checkbox', { name: 'Выбрать: Слой «Землетрясения USGS»' }).uncheck();
  await bar(page).getByRole('button', { name: 'Установить' }).click();
  await expect(dialog(page)).toContainText('вместе с картой');
  await dialog(page).getByRole('button', { name: 'Установить' }).click();
  const going = page.getByRole('region', { name: 'Ход установки' });
  await going.getByRole('button', { name: /^Отменить: .*Монако/ }).click();
  await expect(going).toContainText('Отменено');
  await going.getByRole('button', { name: /^Повторить: .*Монако/ }).click();
  await expect(going.getByRole('button', { name: /^Отменить: .*Монако/ })).toBeVisible();
  expect(fake.log.filter((l) => l.startsWith('install'))).toEqual(['install map:monaco terrain:monaco', 'install map:monaco']);
});

test('the filter asks the server and can be taken off', async ({ page }) => {
  const fake = new Hub();
  await open(page, fake);
  await page.getByRole('searchbox').fill('мон');
  await expect(page.getByText('2 записи')).toBeVisible();
  for (const [label, option] of [['Что показать', 'Карты'], ['Страна', 'Казахстан'], ['Размер', 'До 10 МБ'], ['Лицензия', 'ODbL-1.0']] as const) {
    await page.getByRole('combobox', { name: label }).click();
    await page.getByRole('option', { name: option, exact: true }).click();
  }
  await expect.poll(() => Object.fromEntries(new URLSearchParams(fake.asked.at(-1)))).toEqual({ q: 'мон', group: 'map', country: 'KZ', license: 'ODbL-1.0', max_bytes: String(10 * MB) });
  await page.getByRole('searchbox').fill('нет такого');
  await expect(page.getByText('Ничего не подошло')).toBeVisible();
  await page.getByRole('button', { name: 'Сбросить отбор' }).click();
  await expect(page.getByRole('heading', { name: /^Можно установить/ })).toBeVisible();
});

test('an area chosen on the map', async ({ page }) => {
  const fake = new Hub();
  await open(page, fake);
  await page.getByRole('combobox', { name: 'Территория' }).click();
  await page.getByRole('option', { name: 'Выбрать на карте' }).click();
  await expect(page.getByRole('dialog', { name: 'Управление' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Готово' }).click();
  await expect(page.getByText('Показано то, что пересекается с областью')).toBeVisible();
  await expect.poll(() => fake.asked.at(-1)).toMatch(/^bbox=/);
});

test('reasons and refusals in words', async ({ page }) => {
  const fake = new Hub();
  fake.refuse = 'in_use';
  await open(page, fake);
  await expect(page.getByText('В хранилище есть только дополнение к версии, которой здесь нет.')).toBeVisible();
  await expect(page.getByText('Нужен договор или разрешение владельца данных.')).toBeVisible();
  await expect(page.getByRole('checkbox', { name: 'Выбрать: Карта «Тувалу»' })).toBeDisabled();
  await page.getByRole('checkbox', { name: 'Выбрать: Карта «Казахстан»' }).check();
  await bar(page).getByRole('button', { name: 'Обновить' }).click();
  await dialog(page).getByRole('button', { name: 'Обновить' }).click();
  await expect(page.getByText('Для чего-то из выбранного уже идёт задание.')).toBeVisible();
});

test('no room: said before the start', async ({ page }) => {
  const fake = new Hub();
  fake.free = 200 * MB;
  await open(page, fake);
  await page.getByRole('checkbox', { name: 'Выбрать: Карта «Казахстан»' }).check();
  await expect(bar(page)).toContainText('Не хватит места: нужно до 964 МБ');
  await expect(bar(page).getByRole('button', { name: 'Обновить' })).toBeDisabled();
});

test('air-gapped without a repository: leads to the upload', async ({ page }) => {
  const fake = new Hub();
  fake.configured = false;
  fake.items = ITEMS.filter((i) => i.state === 'unavailable');
  await open(page, fake);
  await expect(page.getByText('Её никто не предлагает: хранилище обновлений не задано.')).toBeVisible();
  await page.getByRole('button', { name: 'Загрузить пакет файлом' }).first().click();
  await expect(page).toHaveURL(/admin=updates/);
  await expect(page.getByRole('region', { name: 'Пакеты', exact: true })).toBeInViewport();
});

test('only administrators have the tab', async ({ page }) => {
  const fake = new Hub();
  fake.user = { ...fake.user, role: 'viewer' };
  await fake.install(page);
  await page.goto('/#admin=hub');
  await expect(page.getByRole('button', { name: 'Слои' })).toBeVisible();
  await expect(page.getByText('Data Hub')).toHaveCount(0);
  expect(fake.asked).toEqual([]);
});

for (const colorScheme of THEMES)
  test.describe(colorScheme, () => {
    test.use({ colorScheme });
    test('looks right', async ({ page }) => {
      const fake = new Hub();
      await open(page, fake);
      await page.getByRole('button', { name: 'Выбрать все: 3' }).click();
      for (const [width, height] of SIZES) {
        await page.setViewportSize({ width, height });
        await look(page, 'hub');
      }
      await page.getByRole('button', { name: 'Подробнее: Карта «Казахстан»' }).click();
      await expect(page.getByRole('heading', { name: 'Версии на сервере' })).toBeVisible();
      for (const [width, height] of SIZES) {
        await page.setViewportSize({ width, height });
        await look(page, 'hub-page');
      }
    });
  });
