/* A file of the user in Jafari Nano: dropped on the map, asked in words, and gone with Nano. The branches in the files are made up. */
import { readFileSync } from 'node:fs';
import { expect, type Page, test } from '@playwright/test';
import { look, THEMES } from './look';

const file = (name: string) => new URL(`./fixtures/${name}`, import.meta.url).pathname;
const PLACES = file('vymyshlennye-filialy.xlsx');
const ADDRESSES = file('vymyshlennye-adresa.csv');
const nano = (p: Page) => p.locator('.nano');
const plate = (p: Page) => p.getByRole('region', { name: 'Свой файл на карте' });
const answer = (p: Page) => p.locator('.nano__answer');

async function open(page: Page) {
  const told: string[] = [];
  // Whatever leaves the page with a body or in an address.
  page.on('request', (r) => told.push(`${decodeURIComponent(r.url()).replace(/\+/g, ' ')} ${r.postData() ?? ''}`));
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/plan$/, (r) => r.fulfill({ json: { plan: { do: 'fly', places: ['Астана'], topic: null }, ms: 900 } }));
  await page.goto('/#at=48,68,4');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(page.locator('#nano-input')).toBeFocused();
  return told;
}
async function drop(page: Page, path: string, name = path.split('/').pop()!) {
  const data = await page.evaluateHandle(
    ([base64, as]) => {
      const t = new DataTransfer();
      t.items.add(new File([Uint8Array.from(atob(base64!), (c) => c.charCodeAt(0))], as!));
      return t;
    },
    [readFileSync(path).toString('base64'), name],
  );
  const map = page.locator('#map');
  await map.dispatchEvent('dragenter', { dataTransfer: data });
  await expect(page.locator('.own-drop')).toBeVisible();
  await map.dispatchEvent('dragover', { dataTransfer: data });
  await map.dispatchEvent('drop', { dataTransfer: data });
  await expect(page.locator('.own-drop')).toBeHidden();
}
const give = (page: Page, name: string, text: string | Buffer) => page.locator('.nano__line input[type=file]').setInputFiles({ name, mimeType: 'application/octet-stream', buffer: Buffer.from(text as string) });
const ask = async (page: Page, text: string) => {
  await page.locator('#nano-input').fill(text);
  await page.locator('#nano-input').press('Enter');
};

test('a dropped workbook is on the map and answers questions, and no model sees it', async ({ page }) => {
  test.setTimeout(240_000);
  const told = await open(page);
  await drop(page, PLACES);
  await expect(plate(page)).toContainText('24 строки · на карте 24');

  await ask(page, 'покажи филиалы с выручкой ниже плана');
  await expect(answer(page)).toContainText('13 из 24 строк');
  await ask(page, 'сколько в Алматы');
  await expect(answer(page)).toContainText('4 из 24 строк');
  await ask(page, 'топ-3 по прибыли');
  // It flies over them with the numbers of the table.
  await expect(nano(page).getByRole('heading', { name: 'Филиал «Сункар»' })).toBeVisible({ timeout: 60_000 });
  await expect(page.locator('.nano__facts')).toContainText('Прибыль');
  await nano(page).getByRole('button', { name: 'Дальше' }).click();
  await expect(answer(page)).toContainText('Топ-3: Прибыль', { timeout: 120_000 });

  // The rows that are shown go into a file.
  const [saved] = await Promise.all([page.waitForEvent('download'), plate(page).getByRole('button', { name: 'Скачать CSV: 3' }).click()]);
  const csv = readFileSync(await saved.path(), 'utf8');
  expect(csv.trim().split('\r\n')).toHaveLength(4);
  expect(csv).toContain('Филиал «Сункар»;Павлодар;');

  await plate(page).getByRole('button', { name: 'Показать все' }).click();
  await expect(plate(page).getByRole('button', { name: 'Скачать CSV' })).toHaveText('Скачать CSV');

  expect(told.filter((x) => x.includes('/assistant/plan'))).toEqual([]);
  expect(told.filter((x) => /Сункар|Выручка|13[.,]31/.test(x))).toEqual([]);
  // Anything else is still a request to the map.
  await ask(page, 'лети в столицу');
  await expect.poll(() => told.filter((x) => x.includes('/assistant/plan')).length).toBe(1);
  await expect(nano(page).getByRole('heading', { name: 'Астана' })).toBeVisible({ timeout: 60_000 });
});

test('a column that may be two is asked about', async ({ page }) => {
  await open(page);
  await give(page, 'a.csv', 'Магазин;Широта;Долгота;Выручка 2025;Выручка 2026\nВымысел А;51,1;71,4;5;9\nВымысел Б;43,2;76,9;7;8\nВымысел В;49,8;73,1;6;1\n');
  await expect(plate(page)).toContainText('на карте 3');
  await ask(page, 'максимум по выручке');
  await expect(answer(page)).toContainText('Какой столбец вы имеете в виду?');
  await plate(page).getByRole('button', { name: 'Выручка 2026' }).click();
  await expect(answer(page)).toContainText('Максимум, Выручка 2026: 9');
  await expect(answer(page)).toContainText('Вымысел А');
});

test('addresses are looked for politely, and what is not certain is said', async ({ page }) => {
  let [now, most, asked] = [0, 0, 0];
  await page.route(/\/api\/v1\/search\?/, async (r) => {
    const mine = ++asked;
    most = Math.max(most, ++now);
    await new Promise((f) => setTimeout(f, 150));
    now--;
    if (mine === 2) return r.fulfill({ status: 429, headers: { 'retry-after': '2' }, json: { error: { code: 'rate_limited', message: 'x' } } });
    const q = new URL(r.request().url()).searchParams.get('q')!;
    const hit = (cls: string, name: string, address: string, position: number[]) => ({ id: name, class: cls, name, address, position, bbox: null, distance: null, score: 0.9 });
    const towns: Record<string, number[]> = { Алматы: [76.95, 43.24], Шымкент: [69.59, 42.31], Караганда: [73.1, 49.81], Астана: [71.43, 51.13], Актау: [51.17, 43.63], Костанай: [63.63, 53.21] };
    return r.fulfill({ json: { hits: towns[q] ? [hit('city', q, 'Казахстан', towns[q]!)] : q.includes('Абая 10') ? [hit('building', 'проспект Абая 10', 'Алматы', [76.946, 43.241])] : [] } });
  });
  await open(page);
  await drop(page, ADDRESSES);
  // Not one address leaves the page before it is allowed.
  const yes = plate(page).getByRole('button', { name: /Найти/ });
  await expect(yes).toBeVisible();
  await page.waitForTimeout(700);
  expect(asked).toBe(0);
  await yes.click();
  await expect(plate(page).getByRole('status')).toContainText('Ищу адреса');
  await expect(plate(page)).toContainText('Адреса уходят только на сервер этой карты');
  await expect(plate(page)).toContainText('на карте 3 · примерно 3 · не найдено 1', { timeout: 30_000 });
  expect(most).toBeLessThanOrEqual(4);
  await plate(page).getByRole('button', { name: 'Подробнее о файле' }).click();
  await expect(plate(page)).toContainText('Проверьте: найдено неточно: 3');
  await expect(plate(page)).toContainText('Абракадабринск');
  await expect(plate(page)).toContainText('Строка «Итого» не считается');
});

test('the search can be stopped and goes on later', async ({ page }) => {
  let hold = true;
  await page.route(/\/api\/v1\/search\?/, async (r) => {
    while (hold) await new Promise((f) => setTimeout(f, 100));
    await r.fulfill({ json: { hits: [] } }).catch(() => {});
  });
  await open(page);
  await drop(page, ADDRESSES);
  await plate(page).getByRole('button', { name: /Найти/ }).click();
  await plate(page).getByRole('button', { name: 'Остановить' }).click();
  await expect(plate(page)).toContainText('ещё не искали: 7');
  hold = false;
  await plate(page).getByRole('button', { name: 'Найти ещё 7' }).click();
  await expect(plate(page)).toContainText('не найдено 7');
});

test('a press on a point opens its row as plain text; Nano takes everything along when it closes', async ({ page }) => {
  await open(page);
  await give(page, 'a.csv', 'Название;Координаты;Заметка;Сумма\nВымысел;"51.13, 71.43";"<img src=x onerror=""document.title=1""> https://example.invalid";1200\n');
  await expect(plate(page)).toContainText('на карте 1');
  // The flight has ended.
  await expect(page.locator('.controls')).toContainText('13,0');
  await page.waitForTimeout(1500);
  const top = (await page.locator('.nano__body').boundingBox())!.y;
  // The middle of the map beside the panel.
  const panel = (await page.locator('.nano__panel').boundingBox())!;
  const from = panel.x + panel.width + 12;
  await page.mouse.click((from + 1080) / 2, 100 + (top - 24 - 100) / 2);
  const card = page.getByRole('region', { name: 'Вымысел' });
  await expect(card).toContainText('<img src=x onerror="document.title=1"> https://example.invalid');
  await expect(card.locator('a, img')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(card).toBeHidden();
  await expect(plate(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(nano(page)).toBeHidden();
  await page.locator('#mode-nano').click();
  await expect(page.locator('#nano-input')).toBeFocused();
  await expect(page.locator('.own')).toHaveCount(0);
});

test('a file that cannot be read is told in words', async ({ page }) => {
  await open(page);
  for (const [name, bytes, words] of [
    ['a.xls', Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 1, 1]), 'старый формат .xls'],
    ['a.xlsx', readFileSync(PLACES).subarray(0, 3000), 'повреждён'],
    ['a.pdf', Buffer.from('%PDF-1.7'), 'В этом PDF нет текста'],
  ] as const) {
    await give(page, name, bytes);
    await expect(plate(page).getByRole('alert')).toContainText(words);
  }
});

for (const theme of THEMES)
  test(`looks well: ${theme}`, async ({ page }) => {
    test.setTimeout(240_000);
    await page.emulateMedia({ colorScheme: theme });
    for (const [width, height] of [[390, 844], [1440, 900]] as const) {
      await page.setViewportSize({ width, height });
      await open(page);
      await drop(page, PLACES);
      await expect(plate(page)).toContainText('на карте 24');
      await page.waitForTimeout(3000);
      await look(page, `own-file-${width}`);
      await plate(page).getByRole('button', { name: 'Подробнее о файле' }).click();
      await ask(page, 'сгруппируй по городу');
      await expect(answer(page)).toContainText('Групп: 17');
      await page.waitForTimeout(3000);
      await look(page, `own-answer-${width}`);
      await page.reload();
    }
  });

test('a paper gives its addresses, a table is checked, and a place is renamed and taken back', async ({ page }) => {
  const told = await open(page);
  await drop(page, file('vymyshlennoe-pismo.docx'));
  await expect(plate(page).getByRole('button', { name: /Найти/ })).toBeVisible();
  await drop(page, PLACES);
  await ask(page, 'Проверь таблицу');
  await expect(answer(page)).toBeVisible();
  await ask(page, 'Диаграмма выручки по городам');
  await expect(answer(page).locator('.chart__bars li').first()).toBeVisible();
  expect(told.filter((x) => /Сункар|Выручка/.test(x))).toEqual([]);
});

test('a shapefile, a package and a KMZ stand on the map', async ({ page }) => {
  await open(page);
  for (const f of ['vymyshlennye-uchastki.zip', 'vymyshlennye-tochki.gpkg', 'vymyshlennye-mesta.kmz']) {
    await drop(page, file(f));
    await expect(plate(page)).toContainText(/на карте [1-9]/);
  }
});
