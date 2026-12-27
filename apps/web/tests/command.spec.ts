/* Command Center. The answers are written here: a critical earthquake, a source out of date or a silent device cannot be ordered. */
import { expect, type Page, type Route, test } from '@playwright/test';
import { look, SIZES, THEMES } from './look';

type Json = Record<string, unknown>;
type Role = 'viewer' | 'editor' | 'owner';
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
const NONE = { invalid: 0, future: 0, too_old: 0, repeated: 0, too_fast: 0 };
const event = (object: string, kind: string, severity: string, value: number, minutes: number, position: [number, number], place = ''): Json => ({
  id: 1, source: kind === 'fire' ? 'firms' : 'quakes', object, kind, severity, value, names: place ? { en: place } : {}, at: ago(minutes), position, observed: ago(minutes), status: 'current', also: [],
});
const source = (id: string, kind: string, name: string, o: Json = {}): Json => ({
  id, kind, names: { ru: name }, data: 'observation', status: 'current', enabled: true, version: 1, observed: ago(20), fetched: ago(5), fresh_for: 21600, license: 'CC-BY-4.0', attribution: name, counts: { info: 1, warning: 1, critical: 0 },
  rule: { prop: 'magnitude', names: { ru: 'Магнитуда' }, unit: null, steps: [[-10, 'info'], [4.5, 'warning'], [6, 'critical']] }, ...o,
});

/** The part of the server this mode talks to. */
class Fake {
  events = [event('a', 'earthquake', 'warning', 5.1, 30, [76.9, 43.1], '20 km S of Almaty'), event('b', 'earthquake', 'info', 2.7, 90, [71.4, 51.1]), event('c', 'fire', 'info', 61.3, 200, [69.6, 42.3])];
  sources = [source('quakes', 'earthquake', 'Землетрясения'), source('firms', 'fire', 'Тепловые точки', { status: 'stale', rule: { prop: 'frp', names: { ru: 'Мощность излучения' }, unit: 'MW', steps: [[0, 'info'], [100, 'warning']] } })];
  groups: Json[] = [];
  watches: Json[] = [];
  alerts: Json[] = [];
  tracks = { enabled: false, days: 30, most_days: 365 };
  devices: Json[] = [];
  asked: string[] = [];
  constructor(readonly role: Role | null) {}

  async install(page: Page) {
    await page.route('**/api/v1/auth/me', (r) => (this.role ? r.fulfill({ json: { organization: { id: 'o', name: 'Проверка' }, user: { id: 'u', login: 'user', name: 'Проверяющий', role: this.role, origin: 'local', totp: false } } }) : r.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: '' } } })));
    await page.route('**/api/v1/users', (r) => r.fulfill({ json: [1, 2, 3].map((i) => ({ id: `u${i}`, login: `l${i}`, name: `Сотрудник ${i}`, role: ['viewer', 'admin', 'owner'][i - 1], disabled: false })) }));
    await page.route('**/api/v1/briefs/plan', (r) => r.fulfill({ json: null }));
    for (const list of ['places', 'layers', 'keys', 'audit', 'briefs', 'drills', 'channels', 'arrivals', 'assistant/commands']) await page.route(new RegExp(`/api/v1/${list}(\\?.*)?$`), (r) => r.fulfill({ json: [] }));
    await page.route(/\/api\/v1\/(events|watches|alerts|tracks)\b/, (r) => this.answer(r));
  }
  async answer(r: Route) {
    const url = new URL(r.request().url());
    const path = url.pathname.replace('/api/v1', '');
    const method = r.request().method();
    this.asked.push(`${method} ${path}${url.search}`);
    const now = new Date().toISOString();
    const body = () => r.request().postDataJSON() as Json;
    const q = url.searchParams;
    if (path === '/events' || path === '/events/marks') {
      const [kinds, from] = [q.get('kinds')?.split(','), ['info', 'warning', 'critical'].indexOf(q.get('severity') ?? 'info')];
      const all = this.events.filter((e) => (!kinds || kinds.includes(e.kind as string)) && ['info', 'warning', 'critical'].indexOf(e.severity as string) >= from);
      if (path === '/events/marks') return r.fulfill({ json: { marks: [...all.map((e) => ({ at: e.position, n: 1, event: e })), ...this.groups], truncated: false, grid: { zoom: Math.floor(Number(q.get('zoom'))), among: 1 }, now } });
      const [limit, start] = [Number(q.get('limit') ?? 100), Number(q.get('after') ?? 0)];
      return r.fulfill({ json: { events: all.slice(start, start + limit), next: start + limit < all.length ? String(start + limit) : null, now } });
    }
    if (path === '/events/summary') {
      const kinds: Record<string, Record<string, number>> = {};
      for (const e of this.events) (kinds[e.kind as string] ??= { info: 0, warning: 0, critical: 0 })[e.severity as string]! += 1;
      return r.fulfill({ json: { kinds, sources: this.sources, now } });
    }
    if (path.endsWith('/nearby'))
      return r.fulfill({ json: { position: [76.9, 43.1], radius_km: Number(q.get('radius_km')), partial: false, more_layers: false, layers: [{ id: 'health', origin: 'map', source: null, name: null, count: 12, objects: [{ id: 'n1', name: 'Больница № 4', category: null, position: [76.91, 43.2], distance_km: 11.2 }] }] } });
    if (path === '/watches' && method === 'GET') return r.fulfill({ json: this.watches });
    if (path === '/watches') {
      const w = { id: `w${this.watches.length}`, enabled: true, author: 'user', created: now, updated: now, layer_missing: false, skipped: 0, ...body() };
      this.watches.push(w);
      return r.fulfill({ status: 201, json: w });
    }
    if (path.startsWith('/watches/')) {
      const i = this.watches.findIndex((w) => w.id === path.split('/')[2]);
      if (method === 'DELETE') this.watches.splice(i, 1);
      else Object.assign(this.watches[i]!, body());
      return method === 'DELETE' ? r.fulfill({ status: 204 }) : r.fulfill({ json: this.watches[i]! });
    }
    if (path === '/alerts') {
      const open = this.alerts.filter((a) => !a.acknowledged);
      const state = q.get('state');
      return r.fulfill({ json: { open: open.length, alerts: state === 'open' ? open : state === 'all' ? this.alerts : this.alerts.filter((a) => a.acknowledged), next: null, now } });
    }
    if (path.endsWith('/ack')) {
      const a = this.alerts.find((x) => x.id === path.split('/')[2])!;
      a.acknowledged = { at: now, by: 'user' };
      return r.fulfill({ json: a });
    }
    if (path === '/tracks/settings') return r.fulfill({ json: method === 'PATCH' ? Object.assign(this.tracks, body()) : this.tracks });
    if (path === '/tracks/devices') return r.fulfill({ json: this.devices });
    if (path === '/tracks/latest')
      return this.tracks.enabled ? r.fulfill({ json: { days: 30, now, devices: this.devices.map((d) => ({ id: d.id, name: d.name, at: d.last, position: [76.95, 43.25], speed: 10, heading: null, stale: d.id === 'TEST-old' })) } }) : r.fulfill({ status: 409, json: { error: { code: 'disabled', message: '' } } });
    if (path === '/tracks/import') {
      this.devices.push(device(q.get('device')!));
      return r.fulfill({ json: { accepted: 7, rejected: { ...NONE, repeated: 2 } } });
    }
    if (path.startsWith('/tracks/devices/')) {
      const i = this.devices.findIndex((d) => d.id === path.split('/')[3]);
      if (method === 'DELETE') this.devices.splice(i, 1);
      return r.fulfill(method === 'DELETE' ? { status: 204 } : { json: Object.assign(this.devices[i]!, body()) });
    }
    // Ten minutes on the way, an hour of silence, ten minutes more.
    const fix = (m: number, x: number) => ({ at: ago(m), position: [x, 43.25], speed: 10, heading: null });
    return r.fulfill({ json: { id: path.split('/')[2], name: null, step: 0, gap: 300, points: 4, next: null, segments: [[fix(90, 76.8), fix(80, 76.85)], [fix(20, 76.95), fix(10, 77)]] } });
  }
}
const device = (id: string): Json => ({ id, name: null, access: { role: 'admin', users: null }, created: ago(60), last: ago(10) });
const alert = (e: Json): Json => ({ ...e, id: 'al1', seq: 1, watch: { id: 'w0', name: 'Сильные у Алматы' }, opened: ago(3), raised: null, ended: null, acknowledged: null });

async function open(page: Page, role: Role | null, change?: (f: Fake) => void) {
  const fake = new Fake(role);
  change?.(fake);
  await fake.install(page);
  await page.goto('/#p=command');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return fake;
}
const section = (p: Page, name: string) => p.getByRole('navigation', { name: 'Разделы' }).getByRole('button', { name });
const mode = (p: Page) => p.locator('#sheet');
/** What stays on the map without the sheet. */
const plate = (p: Page) => p.getByRole('region', { name: 'Ситуационный центр' }).and(p.locator('.over'));

test.describe('on a wide screen', () => {
  test.use({ viewport: { width: 1440, height: 900 } });

  test('the feed is chosen by kind and level, an event opens with what is near it, the map stays the usual one', async ({ page }) => {
    const fake = await open(page, 'editor');
    const feed = mode(page).getByRole('list', { name: 'События', exact: true });
    await expect(feed.getByRole('listitem')).toHaveCount(3);
    await expect(feed).toContainText('Тепловая точка, 61,3');
    // The usual map is still here: the centre is added to it.
    await expect(page.locator('#search-input')).toBeVisible();
    await expect(page.locator('#mode-layers')).toBeVisible();
    await expect(mode(page).getByText('Уровень — наше правило, а не официальное предупреждение.').first()).toBeVisible();
    await page.getByRole('button', { name: 'Тепловые точки', exact: true }).click();
    await expect(feed.getByRole('listitem')).toHaveCount(1);
    await page.getByRole('button', { name: 'Тепловые точки', exact: true }).click();
    await feed.getByRole('button', { name: /Землетрясение 5,1/ }).click();
    await expect(page.getByRole('heading', { name: 'Землетрясение 5,1' })).toBeVisible();
    await page.getByRole('button', { name: /Больница № 4/ }).click();
    await expect(page.locator('.pin--pin')).toHaveAttribute('aria-label', 'Больница № 4');
    expect(fake.asked.some((a) => a.startsWith('GET /tracks/latest'))).toBe(false);
    await page.keyboard.press('Escape');
    await expect(mode(page)).toBeHidden();
    // Without its sheet the mode is on until it is switched off.
    await expect(plate(page)).toContainText('Критическое');
    await plate(page).getByRole('button', { name: /Внимание/ }).click();
    await expect.poll(() => fake.asked.some((a) => /^GET \/events\/marks\?.*severity=warning/.test(a))).toBe(true);
    await page.locator('#mode-layers').click();
    await expect(page.locator('#sheet').getByRole('heading', { name: /^Слои/ })).toBeVisible();
    await expect(plate(page)).toBeVisible();
    await expect(page).toHaveURL(/ev=1&p=layers/);
    await page.locator('#mode-command').click();
    await expect(plate(page)).toBeHidden();
    await expect(page.locator('#sheet').getByRole('heading', { name: /^Слои/ })).toBeVisible();
    await expect(page).not.toHaveURL(/ev=1/);
    await page.locator('#mode-command').click();
    await expect(plate(page)).toBeVisible();
  });

  test('thousands of events come page by page and are rings on the map', async ({ page }) => {
    const fake = await open(page, null, (f) => {
      f.events = Array.from({ length: 250 }, (_, i) => event(`f${i}`, 'fire', 'info', 5, i + 1, [20 + (i % 50), 5]));
      f.groups = [{ at: [71, 48], n: 4100, bounds: [60, 42, 82, 54], by: { info: 4000, critical: 100 } }];
    });
    const rows = mode(page).getByRole('list', { name: 'События', exact: true }).getByRole('listitem');
    await expect(rows).toHaveCount(100);
    await mode(page).getByRole('button', { name: 'Показать ещё' }).click();
    await expect(rows).toHaveCount(200);
    await mode(page).getByRole('button', { name: 'Показать ещё' }).click();
    await expect(rows).toHaveCount(250);
    expect(fake.asked.filter((a) => a.includes('after=')).length).toBe(2);
    expect(fake.asked.some((a) => /^GET \/events\/marks\?.*zoom=\d/.test(a))).toBe(true);
  });

  test('something critical is said aloud, once, and not when the mode opens', async ({ page }) => {
    await page.clock.install();
    const fake = await open(page, null, (f) => f.events.push(event('old', 'earthquake', 'critical', 6.2, 300, [80, 45])));
    const news = page.locator('.command__arrived');
    await expect(news).toHaveAttribute('aria-live', 'polite');
    await expect(news).toBeEmpty();
    fake.events.unshift(event('new', 'earthquake', 'critical', 7.4, 1, [77.2, 43], '30 km SE of Almaty'));
    await page.clock.runFor(16_000);
    await expect(news).toContainText('Новое критическое событие: Землетрясение 7,4');
    await news.getByRole('button', { name: 'Показать' }).click();
    await expect(page.getByRole('heading', { name: 'Землетрясение 7,4' })).toBeVisible();
    await expect(news).toBeEmpty();
  });

  test('nothing is asked while the page is out of sight, and what is known stays without the server', async ({ page }) => {
    await page.clock.install();
    const fake = await open(page, null);
    await expect(mode(page).getByRole('list', { name: 'События', exact: true }).getByRole('listitem')).toHaveCount(3);
    const hide = (hidden: boolean) => page.evaluate((h) => {
      Object.defineProperty(document, 'hidden', { configurable: true, get: () => h });
      document.dispatchEvent(new Event('visibilitychange'));
    }, hidden);
    await hide(true);
    const before = fake.asked.length;
    await page.clock.runFor(120_000);
    expect(fake.asked).toHaveLength(before);
    await page.route(/\/api\/v1\/events\b/, (r) => r.abort());
    await hide(false);
    await page.clock.runFor(1000);
    await expect(page.getByText(/Нет связи с сервером\. Показано то/)).toBeVisible();
    await expect(mode(page).getByRole('list', { name: 'События', exact: true }).getByRole('listitem')).toHaveCount(3);
  });

  test('a rule with an area is made, changed, switched off and deleted; an alert is accepted', async ({ page }) => {
    const fake = await open(page, 'editor', (f) => f.alerts.push(alert(f.events[0]!)));
    await section(page, 'Оповещения').click();
    await mode(page).getByRole('button', { name: /^Принять/ }).click();
    await expect(page.getByText('Новых оповещений нет')).toBeVisible();
    expect(fake.asked).toContain('POST /alerts/al1/ack');
    await section(page, 'Правила').click();
    await page.getByRole('button', { name: 'Новое правило' }).click();
    await page.getByLabel('Название').fill('Сильные у Алматы');
    await page.getByRole('radio', { name: 'Область' }).click();
    await page.getByRole('button', { name: 'Создать правило' }).click();
    await expect(page.getByRole('alert')).toHaveText('Поставьте не меньше трёх вершин');
    for (const [x, y] of [[560, 300], [800, 300], [700, 600]] as const) await page.mouse.click(x, y);
    await expect(page.getByText('3 вершины')).toBeVisible();
    await page.getByRole('button', { name: 'Создать правило' }).click();
    await expect(page.getByRole('list', { name: 'Правила' })).toContainText('область, 3 вершины');
    expect(fake.watches[0]).toMatchObject({ name: 'Сильные у Алматы', kinds: [], severity: 'warning' });
    await page.getByRole('switch', { name: /Сильные у Алматы/ }).click();
    await expect.poll(() => fake.watches[0]?.enabled).toBe(false);
    await page.getByRole('button', { name: 'Удалить: Сильные у Алматы' }).click();
    await page.getByRole('alertdialog').getByRole('button', { name: 'Удалить' }).click();
    await expect(page.getByText('Правил ещё нет')).toBeVisible();
  });

  test('positions are off until the owner has read who will see them; a track stands still where nothing is known', async ({ page }) => {
    const fake = await open(page, 'owner');
    await section(page, 'Устройства').click();
    await page.getByRole('button', { name: 'Включить сбор' }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toContainText('Новое устройство видят только администраторы и владельцы');
    await expect(dialog).toContainText('Сейчас это 2 человека');
    expect(fake.tracks.enabled).toBe(false);
    await dialog.getByRole('button', { name: 'Включить сбор' }).click();
    await expect(page.getByText('Устройств ещё нет')).toBeVisible();
    await page.getByRole('button', { name: 'Загрузить трек' }).click();
    await dialog.locator('input[type=file]').setInputFiles({ name: 'day.csv', mimeType: 'text/csv', buffer: Buffer.from('time,lon,lat\n') });
    await dialog.getByLabel('Номер устройства').fill('TEST-1');
    await expect(dialog).toContainText('сначала его увидят только администраторы');
    await dialog.getByRole('button', { name: 'Загрузить' }).click();
    await expect(dialog).toContainText('Принято: 7 точек');
    await expect(dialog).toContainText('такая точка уже есть: 2');
    await dialog.getByRole('button', { name: 'Открыть трек' }).click();
    const slider = page.getByRole('slider', { name: 'Момент' });
    await expect(slider).toBeVisible();
    await slider.fill(String(Date.now() - 50 * 60_000));
    await expect(page.getByText(/1\sч без данных: отметка стоит там/)).toBeVisible();
    await page.getByRole('radio', { name: '×300' }).click();
    await page.getByRole('button', { name: 'Пуск' }).click();
    await expect(page.getByText(/без данных: отметка стоит/)).toBeHidden();
    await expect(page.getByRole('button', { name: 'Пуск' })).toBeVisible({ timeout: 15_000 });
    await page.locator('.command__head').getByRole('button', { name: 'Назад' }).click();
    await expect(page.getByText('Кому видно: Только администраторам')).toBeVisible();
    await page.getByRole('button', { name: 'Открыть доступ: TEST-1' }).click();
    await dialog.getByRole('combobox', { name: 'Кому видно' }).click();
    await page.getByRole('option', { name: 'Редакторам и администраторам' }).click();
    await dialog.getByRole('button', { name: 'Сохранить' }).click();
    await expect(page.getByText('Кому видно: Редакторам и администраторам')).toBeVisible();
    expect(fake.devices[0]!.access).toEqual({ role: 'editor', users: null });
    await page.getByRole('button', { name: 'Удалить: TEST-1' }).click();
    await page.getByRole('alertdialog').getByRole('button', { name: 'Удалить с историей' }).click();
    await expect(page.getByText('Устройств ещё нет')).toBeVisible();
    // A shorter time erases: it is asked about.
    await page.getByLabel('Хранить, дней').fill('7');
    await page.getByRole('button', { name: 'Сохранить' }).click();
    await expect(page.getByRole('alertdialog')).toContainText('старше 7 дней будут стёрты сразу');
    expect(fake.tracks.days).toBe(30);
  });

  test('an editor loads a track only into a device that is open to them', async ({ page }) => {
    await open(page, 'editor', (f) => {
      f.tracks.enabled = true;
      f.devices.push({ ...device('TEST-1'), access: { role: 'editor', users: null } });
    });
    await page.route('**/api/v1/tracks/import*', (r) => r.fulfill({ status: 404, json: { error: { code: 'not_found', message: '' } } }));
    await section(page, 'Устройства').click();
    await expect(page.getByRole('button', { name: /^(Кому видно|Открыть доступ)/ })).toHaveCount(0);
    await page.getByRole('button', { name: 'Загрузить трек' }).click();
    const dialog = page.getByRole('dialog');
    await dialog.locator('input[type=file]').setInputFiles({ name: 'day.gpx', mimeType: 'application/gpx+xml', buffer: Buffer.from('<gpx/>') });
    await dialog.getByRole('button', { name: 'Загрузить' }).click();
    await expect(dialog.getByRole('alert')).toHaveText('Выберите устройство');
    await dialog.getByRole('combobox', { name: 'Номер устройства' }).click();
    await page.getByRole('option').click();
    await dialog.getByRole('button', { name: 'Загрузить' }).click();
    await expect(dialog.getByRole('alert')).toContainText('оно вам не открыто');
  });

  test('everybody sees only what they may', async ({ page }) => {
    await open(page, 'viewer', (f) => {
      f.tracks.enabled = true;
      f.devices.push(device('TEST-1'), device('TEST-old'));
      f.alerts.push(alert(f.events[0]!));
    });
    await section(page, 'Оповещения').click();
    await expect(mode(page).getByRole('list', { name: 'Оповещения' })).toBeVisible();
    await expect(mode(page).getByRole('button', { name: /^Принять/ })).toHaveCount(0);
    await section(page, 'Правила').click();
    await expect(page.getByText('Правила видят и меняют редакторы')).toBeVisible();
    await section(page, 'Устройства').click();
    await expect(page.getByRole('list', { name: 'Устройства' })).toContainText('Давно нет точек');
    for (const name of [/^Удалить/, /^Кому видно/, /^Открыть доступ/, 'Загрузить трек', 'Сохранить']) await expect(mode(page).getByRole('button', { name })).toHaveCount(0);
  });

  test('without sources it says that nothing is known, not that nothing happened', async ({ page }) => {
    await open(page, 'owner', (f) => (f.events = [], f.sources = []));
    await expect(page.getByText('Источники событий не подключены').first()).toBeVisible();
    await expect(page.getByText('Таких событий нет')).toHaveCount(0);
    await page.getByRole('button', { name: /USGS, весь мир/ }).first().click();
    await expect(page).toHaveURL(/admin=sources&s=usgs-earthquakes|usgs-earthquakes/);
  });
});

for (const theme of THEMES)
  for (const [width, height] of [...SIZES, [1440, 900]] as const)
    test(`every section keeps to the rules, ${theme} ${width}`, async ({ page }) => {
      await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
      await page.setViewportSize({ width, height });
      await open(page, 'owner', (f) => {
        f.tracks.enabled = true;
        f.devices.push(device('TEST-1'), device('TEST-old'));
        f.alerts.push(alert(f.events[0]!));
        f.watches.push({ id: 'w0', name: 'Сильные у Алматы', kinds: ['earthquake'], severity: 'warning', area: { polygon: [[75, 42], [79, 42], [79, 45]] }, enabled: true, author: 'user', layer_missing: false, skipped: 2 });
      });
      await expect(page.getByRole('list', { name: 'События', exact: true }).getByRole('listitem')).toHaveCount(3);
      await look(page, 'command-feed');
      for (const [name, file] of [['Оповещения', 'alerts'], ['Правила', 'rules'], ['Источники', 'sources'], ['Устройства', 'devices']] as const) {
        await section(page, name).click();
        await page.waitForLoadState('networkidle').catch(() => {});
        await look(page, `command-${file}`);
      }
      await page.getByRole('button', { name: 'Трек: TEST-1' }).click();
      await expect(page.getByRole('slider', { name: 'Момент' })).toBeVisible();
      await look(page, 'command-track');
      await section(page, 'Правила').click();
      await page.getByRole('button', { name: 'Изменить: Сильные у Алматы' }).click();
      await look(page, 'command-rule');
      const wide = await page.evaluate(() => [...document.querySelectorAll('.command__body, .command__tabs')].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.className));
      expect(wide).toEqual([]);
    });
