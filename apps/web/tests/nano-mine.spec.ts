/* Places of the user and what happens near them, in Jafari Nano. The branches, the fires, the earthquake and the hurricane are made up: a real one cannot be ordered. */
import { readFileSync } from 'node:fs';
import { expect, type Page, type Route, test } from '@playwright/test';
import { look, THEMES } from './look';

type Json = Record<string, unknown>;
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
const happening = (object: string, kind: string, severity: string, value: number, minutes: number, position: [number, number], names: Json = {}, src = kind): Json => ({
  id: 1, source: src, object, kind, severity, value, names, at: ago(minutes), position, observed: ago(minutes), status: 'current', also: [],
});
const source = (id: string, kind: string, attribution: string): Json => ({
  id, kind, names: { ru: attribution }, data: 'observation', status: 'current', enabled: true, version: 1, observed: ago(20), fetched: ago(5), fresh_for: 21600, license: 'CC-BY-4.0', attribution, counts: { info: 1, warning: 1, critical: 0 },
  rule: { prop: 'x', names: {}, unit: null, steps: [[0, 'info']] },
});

export class World {
  events: Json[] = [
    happening('f1', 'fire', 'info', 12, 200, [76.95, 43.36]), happening('f2', 'fire', 'info', 30, 210, [76.99, 43.35]),
    happening('q1', 'earthquake', 'warning', 5.2, 300, [74.0, 43.4], { ru: '90 км к западу' }),
  ];
  sources = [source('fire', 'fire', 'NASA FIRMS'), source('earthquake', 'earthquake', 'USGS'), source('storm', 'storm', 'NOAA NHC'), source('volcano', 'volcano', 'VAAC'), source('air', 'air', 'Sensor.Community')];
  asked: string[] = [];
  async install(page: Page) {
    await page.route(/\/api\/v1\/events\b/, (r) => this.answer(r));
    await page.route(/\/api\/v1\/sources\/storm\/objects\/s1\b/, (r) =>
      r.fulfill({ json: { id: 's1', layer: 'storm', names: { ru: 'Вымысел' }, category: null, position: [70, 44], props: [{ id: 'gale', names: { ru: 'Ветер от 17 м/с' }, unit: 'km', value: '300/250/200/350' }] } }));
    await page.route(/\/api\/v1\/catalog\/objects\?.*layers=storm\b/, (r) => {
      const cone = [[[70, 44], [75, 48], [79, 50], [80, 52], [74, 53], [70, 51], [70, 44]]];
      return r.fulfill({ json: { layers: { storm: { total: 1, truncated: false, marks: [], shapes: [{ id: 's1-cone', name: 'Вымысел', category: null, color: null, type: 'area', coordinates: [cone] }] } } } });
    });
  }
  async answer(r: Route) {
    const url = new URL(r.request().url());
    const path = url.pathname.replace('/api/v1', '');
    this.asked.push(`${path}${url.search}`);
    const now = new Date().toISOString();
    const q = url.searchParams;
    const kinds = q.get('kinds')?.split(',');
    const [w, s, e, n] = (q.get('bbox') ?? '-180,-90,180,90').split(',').map(Number) as [number, number, number, number];
    const list = this.events.filter((x) => { const [lon, lat] = x.position as [number, number]; return (!kinds || kinds.includes(x.kind as string)) && lon >= w && lon <= e && lat >= s && lat <= n; });
    if (path === '/events/marks') return r.fulfill({ json: { marks: list.map((x) => ({ at: x.position, n: 1, event: x })), truncated: false, grid: { zoom: 1, among: 1 }, now } });
    if (path === '/events/summary') return r.fulfill({ json: { kinds: {}, sources: this.sources, now } });
    return r.fulfill({ json: { events: list, next: null, now } });
  }
}
const HURRICANE = happening('s1', 'storm', 'critical', 45, 60, [70, 44], { ru: 'Вымысел' });
const answer = (p: Page) => p.locator('.nano__answer');
const ask = async (page: Page, text: string) => {
  await page.locator('#nano-input').fill(text);
  await page.locator('#nano-input').press('Enter');
};
async function open(page: Page, world = new World()) {
  const told: string[] = [];
  page.on('request', (r) => told.push(`${decodeURIComponent(r.url()).replace(/\+/g, ' ')} ${r.postData() ?? ''}`));
  await world.install(page);
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/plan$/, (r) => r.fulfill({ json: { plan: { do: 'fly', places: ['Астана'], topic: null }, ms: 900 } }));
  await page.goto('/#at=48,68,4');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(page.locator('#nano-input')).toBeFocused();
  return { told, world };
}
const SHOPS = 'Филиал;Широта;Долгота;Выручка\nВымысел Алматы;43,24;76,92;12000000\nВымысел Астана;51,13;71,43;7000000\nВымысел Тараз;42,9;71,37;15000000\nВымысел Актау;43,65;51,2;4000000\n';
async function shops(page: Page) {
  await page.locator('.nano__line input[type=file]').setInputFiles({ name: 'filialy.csv', mimeType: 'text/csv', buffer: Buffer.from(SHOPS) });
  await expect(page.getByRole('region', { name: 'Свой файл на карте' })).toContainText('на карте 4');
}

test('branches of a table and what is near them', async ({ page }) => {
  test.setTimeout(300_000);
  const { told } = await open(page);
  await shops(page);
  await ask(page, 'какие филиалы рядом с пожарами?');
  await expect(answer(page)).toContainText('Рядом с пожарами: 1 из 4', { timeout: 60_000 });
  await expect(answer(page)).toContainText('Вымысел Алматы');
  await expect(answer(page)).toContainText('2 точки');
  await expect(answer(page)).toContainText('NASA FIRMS');

  await ask(page, 'филиалы с выручкой выше 10 млн, где землетрясение ближе 300 км');
  await expect(answer(page)).toContainText('Рядом с землетрясениями: 2 из 2');
  await expect(answer(page)).toContainText('M\u00A05,2');
  await expect(answer(page)).toContainText('Отбор по таблице');

  const [saved] = await Promise.all([page.waitForEvent('download'), answer(page).getByRole('button', { name: 'Скачать CSV' }).click()]);
  const csv = readFileSync(await saved.path(), 'utf8');
  expect(csv.trim().split('\r\n')).toHaveLength(3);
  expect(csv).toContain('Расстояние, км');
  const [paper] = await Promise.all([page.waitForEvent('download'), answer(page).getByRole('button', { name: 'Отчёт PDF' }).click()]);
  const pdf = readFileSync(await paper.path());
  expect(pdf.subarray(0, 5).toString()).toBe('%PDF-');
  if (process.env.SHOTS) await paper.saveAs(`${process.env.SHOTS}/near.pdf`);

  await ask(page, 'какой филиал ближе всего к Караганде?');
  await expect(answer(page)).toContainText('Ближе всего (Караганда): Вымысел Астана', { timeout: 60_000 });
  await ask(page, 'какие филиалы в зоне урагана?');
  await expect(answer(page)).toContainText('Сейчас ураганов нет');

  // Nothing of the table leaves the page, and no model is asked.
  expect(told.filter((x) => /Вымысел|12000000|76[.,]92/.test(x))).toEqual([]);
  expect(told.filter((x) => x.includes('/assistant/plan'))).toEqual([]);
});

test('a hurricane with its wind and its cone; a source without data is not "nothing"', async ({ page }) => {
  test.setTimeout(240_000);
  const world = new World();
  world.events.push(HURRICANE);
  world.sources = world.sources.filter((s) => s.kind !== 'volcano');
  await open(page, world);
  await shops(page);
  await ask(page, 'какие филиалы в зоне урагана?');
  await expect(answer(page)).toContainText('В зоне урагана: 2 из 4', { timeout: 60_000 });
  await expect(answer(page)).toContainText('в зоне ветра от 17 м/с');
  await expect(answer(page)).toContainText('на возможном пути центра');
  await ask(page, 'какие филиалы под угрозой?');
  await expect(answer(page)).toContainText('Есть опасность', { timeout: 60_000 });
  await expect(answer(page)).toContainText('Нет данных: извержения');
  await expect(answer(page)).toContainText('не официальное предупреждение');
  await ask(page, 'какие филиалы рядом с вулканами?');
  await expect(answer(page)).toContainText('Данных сейчас нет: извержения');
});

test('frost by the real forecast, and what is said without any places', async ({ page }) => {
  test.setTimeout(240_000);
  await open(page);
  await ask(page, 'какие мои объекты рядом с пожарами?');
  await expect(answer(page)).toContainText('не знаю, где ваши объекты', { timeout: 60_000 });
  await shops(page);
  await ask(page, 'где завтра мороз ниже 90?');
  await expect(answer(page)).toContainText('Такой погоды у ваших объектов не будет', { timeout: 60_000 });
  await ask(page, 'в каких филиалах завтра теплее -60?');
  await expect(answer(page)).toContainText('4 из 4', { timeout: 60_000 });
  await expect(answer(page)).toContainText('ECMWF');
});

for (const theme of THEMES)
  for (const [width, height] of [[412, 860], [1280, 720]] as const)
    test(`the answers look right: ${theme}, ${width}`, async ({ page }) => {
      test.setTimeout(300_000);
      await page.emulateMedia({ colorScheme: theme });
      await page.setViewportSize({ width, height });
      const world = new World();
      world.events.push(HURRICANE);
      await open(page, world);
      await shops(page);
      for (const [name, text] of [['mine-near', 'какие филиалы рядом с пожарами?'], ['mine-zone', 'какие филиалы в зоне урагана?'], ['mine-threat', 'какие филиалы под угрозой?']] as const) {
        await ask(page, text);
        await expect(answer(page).getByRole('button', { name: 'Скачать CSV' })).toBeVisible({ timeout: 60_000 });
        await page.waitForTimeout(3000);
        await look(page, name);
      }
    });

const plate = (p: Page) => p.getByRole('region', { name: 'Новое рядом' });
test('a guest is told of what is new, once, while the page is open', async ({ page }) => {
  test.setTimeout(300_000);
  await page.clock.install();
  const { world, told } = await open(page);
  await shops(page);
  await ask(page, 'сообщи, если рядом с филиалами будет пожар или землетрясение');
  await expect(answer(page)).toContainText('Наблюдать:', { timeout: 60_000 });
  await expect(answer(page)).toContainText('только пока эта страница открыта');
  // Nothing is kept before it was agreed to.
  expect(await page.evaluate(() => localStorage.getItem('jm.nanoWatch'))).toBeNull();
  const before = world.asked.length;
  await answer(page).getByRole('button', { name: 'Следить, пока открыта страница' }).click();
  await expect(answer(page)).toContainText('Слежу:');
  expect(await page.evaluate(() => localStorage.getItem('jm.nanoWatch'))).toContain('Вымысел Алматы');
  await expect.poll(() => world.asked.slice(before).filter((x) => x.startsWith('/events/marks')).length).toBeGreaterThan(1);
  await page.waitForTimeout(1000);
  // What was there already is not new.
  await expect(plate(page)).toBeHidden();

  // The source has not changed: it is not read again.
  const quiet = world.asked.length;
  await page.clock.fastForward(61_000);
  await expect.poll(() => world.asked.length).toBeGreaterThan(quiet);
  await page.waitForTimeout(500);
  expect(world.asked.slice(quiet).filter((x) => x.startsWith('/events/marks'))).toEqual([]);

  world.events.push(happening('f9', 'fire', 'info', 50, 5, [71.6, 51.3]), happening('f10', 'fire', 'info', 9, 5, [76.96, 43.361]), happening('q9', 'earthquake', 'info', 3.1, 5, [76.9, 43.2]));
  world.sources = world.sources.map((s) => ({ ...s, fetched: new Date().toISOString() }));
  await page.clock.fastForward(61_000);
  await expect(plate(page)).toContainText('Горячая точка', { timeout: 30_000 });
  await expect(plate(page)).toContainText('от «Вымысел Астана»');
  // One line: the other fire is the one that burnt before, and the shock is too weak.
  await expect(plate(page).getByRole('listitem')).toHaveCount(1);
  await expect(page.locator('.jm-toaster')).toContainText('Горячая точка');
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/watch-news.png` });
  await plate(page).getByRole('listitem').getByRole('button').click();

  world.sources = world.sources.map((s) => ({ ...s, fetched: new Date(Date.now() + 1000).toISOString() }));
  await page.clock.fastForward(61_000);
  await page.waitForTimeout(1500);
  await expect(plate(page).getByRole('listitem')).toHaveCount(1);

  await ask(page, 'за чем ты следишь?');
  await expect(answer(page)).toContainText('в этом браузере');
  await look(page, 'watch-list');
  await answer(page).getByRole('button', { name: /^Убрать наблюдение/ }).click();
  expect(await page.evaluate(() => localStorage.getItem('jm.nanoWatch'))).toBe('[]');
  await ask(page, 'перестань следить');
  await expect(answer(page)).toContainText('ни за чем не слежу');
  expect(told.filter((x) => /Вымысел|76[.,]92/.test(x))).toEqual([]);
});

test('a town is watched by its name', async ({ page }) => {
  test.setTimeout(240_000);
  await open(page);
  await ask(page, 'следи за Карагандой');
  await expect(answer(page)).toContainText('Наблюдать: Караганда', { timeout: 60_000 });
  await answer(page).getByRole('button', { name: 'Следить, пока открыта страница' }).click();
  await ask(page, 'перестань следить за Карагандой');
  await expect(answer(page)).toContainText('Больше не слежу: Караганда');
});

test('the brief of the morning: danger first, what is not known, offered again tomorrow', async ({ page }) => {
  test.setTimeout(300_000);
  const world = new World();
  world.sources = world.sources.map((s) => (s.kind === 'volcano' ? { ...s, status: 'no_data', version: null, fetched: null, observed: null } : s));
  const { told } = await open(page, world);
  await ask(page, 'утренняя сводка');
  await expect(answer(page)).toContainText('Для сводки нужны ваши места', { timeout: 60_000 });
  await shops(page);
  await ask(page, 'что сегодня по моим объектам?');
  await expect(answer(page)).toContainText('Сводка на', { timeout: 60_000 });
  await expect(answer(page)).toContainText('Проверено: 4 объекта');
  await expect(answer(page)).toContainText(/Чего не знаем: [^.]*извержения/i);
  // Two fires, and the shock of 5.2 that is 260 km from one of them.
  await expect(answer(page)).toContainText('Вымысел Алматы');
  await expect(answer(page)).toContainText('ECMWF');
  const saved = page.waitForEvent('download', { timeout: 120_000 });
  await answer(page).getByRole('button', { name: 'Отчёт PDF' }).click();
  const file = await saved;
  if (process.env.SHOTS) await file.saveAs(`${process.env.SHOTS}/brief.pdf`);
  expect(readFileSync((await file.path())!).subarray(0, 5).toString()).toBe('%PDF-');
  await answer(page).getByRole('button', { name: 'Предлагать каждый день' }).click();
  await expect(answer(page)).toContainText('при первом открытии карты за день. Считает');
  if (process.env.SHOTS)
    for (const theme of THEMES)
      for (const [width, height] of [[412, 860], [1280, 720]] as const) {
        await page.emulateMedia({ colorScheme: theme });
        await page.setViewportSize({ width, height });
        await page.waitForTimeout(2500);
        for (const part of ['h2', '.brief']) {
          await answer(page).locator(part).first().scrollIntoViewIfNeeded();
          await page.screenshot({ path: `${process.env.SHOTS}/brief-${part.replace('.', '')}-${theme}-${width}.png` });
        }
      }

  await page.reload();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.waitForTimeout(3000);
  await expect(page.locator('.jm-toaster')).not.toContainText('сводка готова');
  await page.evaluate(() => localStorage.setItem('jm.nanoBrief', JSON.stringify({ on: true, day: '2020-01-01' })));
  await page.reload();
  await expect(page.locator('.jm-toaster')).toContainText('Утренняя сводка', { timeout: 90_000 });
  expect(told.filter((x) => /Вымысел|76[.,]92/.test(x))).toEqual([]);
});
