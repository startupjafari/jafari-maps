/* What Nano leaves on a server for somebody who has signed in: a watch and the brief of the morning. Needs a fresh server with --manage-data and
 * its owner: MINE_LOGIN and MINE_PASSWORD; without them it is skipped. The fires are made up and put in as a file. */
import { expect, type Page, test } from '@playwright/test';

const [LOGIN, PASSWORD] = [process.env.MINE_LOGIN, process.env.MINE_PASSWORD];
test.skip(!LOGIN || !PASSWORD, 'needs a server of its own: MINE_LOGIN');
/** Where the small map of the server is. */
const [LON, LAT] = (process.env.MINE_AT ?? '14.4,35.9').split(',').map(Number) as [number, number];

const fires = {
  id: 'made-up-fires', names: { ru: 'Выдуманные пожары' }, readiness: 'ready', group: 'live', theme: 'tests', color: '#112233', icon: 'dot', shape: 'point', kind: 'observation', bbox: [-180, -90, 180, 90],
  license: { id: 'CC0-1.0', attribution: 'Made up', url: 'https://example.org/l', store: true, redistribute: true },
  schedule: { every: '1h', fresh_for: '2h', at_least: '1m' },
  mapping: { records: 'list', id: 'id', lon: 'lon', lat: 'lat', observed: ['t'], observed_format: 'unix', props: [{ id: 'power', path: 'p', unit: 'MW', names: { ru: 'Мощность' } }] },
  event: { kind: 'fire', severity: { path: 'power', steps: [[1, 'info'], [50, 'warning'], [300, 'critical']] } },
};
const answer = (p: Page) => p.locator('.nano__answer');
const ask = async (page: Page, text: string) => {
  await page.locator('#nano-input').fill(text);
  await page.locator('#nano-input').press('Enter');
};

test('a watch and a brief live on the server', async ({ page, baseURL }) => {
  test.setTimeout(480_000);
  const origin = new URL(baseURL!).origin;
  const send = async <T = unknown>(method: string, path: string, data?: unknown, type = 'application/json'): Promise<T> => {
    const r = await page.request.fetch(`/api/v1${path}`, { method, headers: { origin, 'content-type': type }, data: data as never });
    expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBe(true);
    return (r.status() === 204 ? null : await r.json()) as T;
  };
  const burn = (list: { id: string; lon: number }[]) => send('POST', '/sources/import?source=made-up-fires&format=json', Buffer.from(JSON.stringify({ list: list.map((f) => ({ ...f, lat: LAT, p: 60, t: Math.floor(Date.now() / 1000) - 600 })) })), 'application/octet-stream');

  await page.goto(`/#at=${LAT},${LON},9`);
  await page.locator('#account').click();
  const dialog = page.locator('dialog:not(.jm-dialog--wide)');
  await dialog.getByLabel('Логин').fill(LOGIN!);
  await dialog.getByLabel('Пароль', { exact: true }).fill(PASSWORD!);
  await page.keyboard.press('Enter');
  await expect(dialog).toBeHidden();
  await send('POST', '/sources', { definition: fires });
  await burn([{ id: 'old', lon: LON + 0.05 }]);
  await send('POST', '/places', { name: 'Вымысел склад', position: [LON, LAT] });
  await page.reload();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();

  await ask(page, 'сообщи, если рядом с моими местами будет пожар');
  await expect(answer(page)).toContainText('уйдут на ваш сервер карты', { timeout: 60_000 });
  expect(await send('GET', '/watches')).toEqual([]);
  expect(await send('GET', '/layers')).toEqual([]);
  await answer(page).getByRole('button', { name: 'Сохранить и следить' }).click();
  await expect(answer(page)).toContainText('Слежу:');
  const rules = await send<{ kinds: string[]; area: object }[]>('GET', '/watches');
  expect(rules).toHaveLength(1);
  expect(rules[0]).toMatchObject({ kinds: ['fire'], area: { radius_km: 50 } });
  const layers = await send<{ access: { users: string[] } }[]>('GET', '/layers');
  expect(layers[0]!.access.users).toHaveLength(1);
  // The fire that burnt before is in the list of the server, but it is not news.
  await expect.poll(async () => (await send<{ open: number }>('GET', '/alerts?state=open')).open, { timeout: 60_000 }).toBe(1);
  await page.waitForTimeout(65_000);
  const news = page.getByRole('region', { name: 'Новое рядом' });
  await burn([{ id: 'old', lon: LON + 0.05 }, { id: 'new', lon: LON - 0.1 }]);
  await expect(news).toContainText('Вымысел склад', { timeout: 90_000 });
  await expect(news.getByRole('listitem')).toHaveCount(1);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/server-news.png` });

  // The brief: the hour begins within a minute by a clock that is shifted for it.
  await ask(page, 'утренняя сводка');
  await expect(answer(page)).toContainText('Сводка на', { timeout: 60_000 });
  await expect(answer(page)).toContainText('опасность: 1');
  await expect(answer(page)).toContainText('Чего не знаем');
  await expect(answer(page)).toContainText('Горячие точки: рядом 1 объект');
  await answer(page).getByRole('button', { name: 'Готовить каждый день' }).click();
  await expect(answer(page)).toContainText('Сервер готовит сводку каждый день в 07:00');
  if (process.env.SHOTS) {
    await answer(page).locator('.brief').scrollIntoViewIfNeeded();
    await page.screenshot({ path: `${process.env.SHOTS}/server-brief.png` });
  }
  const [now, home] = [new Date(), -new Date().getTimezoneOffset()];
  const local = now.getUTCHours() * 60 + now.getUTCMinutes() + home;
  // Near midnight the shifted clock must stay on the same day.
  const hour = Math.min(23, Math.round(local / 60));
  const shift = hour * 60 - local - 1;
  await send('PUT', '/briefs/plan', { hour: ((hour % 24) + 24) % 24, offset_minutes: home + shift, zone: 'Etc/Test', places: true, layers: [] });
  await expect.poll(async () => (await send<unknown[]>('GET', '/briefs')).length, { timeout: 150_000, intervals: [3000] }).toBe(1);
  await page.evaluate(() => localStorage.removeItem('jm.nanoBrief'));
  await page.reload();
  await expect(page.locator('.jm-toaster')).toContainText('Утренняя сводка готова', { timeout: 90_000 });
  await page.locator('.jm-toaster').getByRole('button', { name: 'Открыть' }).click();
  await expect(answer(page)).toContainText('Собрано сервером', { timeout: 60_000 });
  await expect(answer(page)).toContainText('Вымысел склад');
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/server-opened.png` });
  await answer(page).getByRole('button', { name: 'Не готовить' }).click();
  await expect(answer(page)).toContainText('может готовить сводку');
  expect(await send('GET', '/briefs')).toEqual([]);

  await ask(page, 'перестань следить');
  await expect(answer(page)).toContainText('Больше не слежу');
  expect(await send('GET', '/watches')).toEqual([]);
});
