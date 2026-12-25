/* The "Layers" panel, thematic layers on the map and cards of objects of sources. The answers of the server are written in
 * fake-layers.ts: a dead source or an old forecast cannot be ordered from a real one. The last part asks a real server. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const AT = '#at=43.2389,76.9455,14';
const sheet = (p: Page) => p.locator('#sheet');
const theme = (p: Page, name: string) => sheet(p).getByRole('switch', { name, exact: true });
const settings = (p: Page, name: string) => sheet(p).getByRole('button', { name: `Настройки слоя «${name}»` });
const ready = async (p: Page) => {
  // The veil comes together with the map: before that it is "hidden" as well.
  await expect(p.locator('#map')).toBeAttached({ timeout: 30_000 });
  await expect(p.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
};

test('layers are switched, found by a word, and live in the address', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  await page.goto(`/${AT}`);
  await ready(page);
  await page.locator('#mode-layers').click();
  await expect(sheet(page).getByRole('heading', { level: 3 })).toHaveText(['Услуги и учреждения', 'Транспорт', 'Природа', 'Наблюдения и прогнозы']);
  await expect(theme(page, 'Образование')).toHaveAccessibleDescription(/12\s480\sобъектов/);
  expect(fake.objects, 'nothing is asked for before a layer is on').toHaveLength(0);

  await sheet(page).getByRole('searchbox', { name: 'Найти слой' }).fill('школ');
  await expect(sheet(page).locator('.theme')).toHaveCount(1);
  await theme(page, 'Образование').click();
  await expect(page).toHaveURL(/l=education/);
  await sheet(page).getByRole('searchbox', { name: 'Найти слой' }).fill('ракеты');
  await expect(sheet(page)).toContainText('Такого слоя нет');
  await sheet(page).getByRole('searchbox', { name: 'Найти слой' }).fill('');

  await settings(page, 'Образование').click();
  await sheet(page).getByRole('switch', { name: /^Школы/ }).click();
  await expect(page).toHaveURL(/l=education:kindergarten\.university\.college/);
  await expect.poll(() => fake.objects.at(-1)?.get('layers')).toBe('education:kindergarten+university+college');
  await sheet(page).getByRole('switch', { name: /^Школы/ }).click();
  await expect(page).toHaveURL(/l=education&/);

  // The map itself: hidden, not shown, is what the address says.
  await expect(theme(page, 'Реки и озёра')).toBeChecked();
  await theme(page, 'Реки и озёра').click();
  await expect(page).toHaveURL(/l=education,-water/);
  await page.reload();
  await expect(theme(page, 'Образование')).toBeChecked();
  await expect(theme(page, 'Реки и озёра')).not.toBeChecked();
  await sheet(page).getByRole('button', { name: 'Выключить все слои' }).click();
  await expect(page).not.toHaveURL(/l=/);
});

test('one request for all layers after the map stops, none for a small move', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  await page.goto(`/${AT}&l=education:school,food,quakes`);
  await ready(page);
  await expect.poll(() => fake.objects.length).toBe(1);
  expect(fake.objects[0]!.get('layers')).toBe('education:school,food,quakes');
  const [w, s, e, n] = fake.objects[0]!.get('bbox')!.split(',').map(Number) as [number, number, number, number];
  expect(w < 76.93 && e > 76.96 && s < 43.23 && n > 43.245).toBe(true);

  const map = page.locator('#map [tabindex="0"]').first();
  await map.focus();
  await page.keyboard.press('ArrowRight');
  await page.waitForTimeout(1500);
  expect(fake.objects, 'the margin covers one step').toHaveLength(1);
  await page.locator('.controls').getByRole('button', { name: 'Приблизить' }).click();
  await expect.poll(() => fake.objects.length).toBe(2);
  await page.waitForTimeout(800);
  expect(fake.objects).toHaveLength(2);
  await page.locator('.controls').getByRole('button', { name: 'Отдалить' }).click();
  await page.waitForTimeout(1500);
  expect(fake.objects, 'the way back is remembered').toHaveLength(2);
});

test('the name appears under a mouse that rests before the marks come', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  let send = () => {};
  const held = new Promise<void>((f) => (send = f));
  await page.route(/\/api\/v1\/catalog\/objects\?/, async (r) => (await held, r.fallback()));
  await page.goto(`/${AT}&l=quakes`);
  await ready(page);
  const box = (await page.locator('#map').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.waitForTimeout(500);
  send();
  await expect(page.locator('#map > .jm-tip')).toHaveText('Сильный толчок', { timeout: 10_000 });
});

test('the name appears under a mouse that waited on the veil', async ({ page }) => {
  await new FakeLayers().install(page);
  let go = () => {};
  const held = new Promise<void>((f) => (go = f));
  await page.route('**/*.wasm', async (r) => (await held, r.continue()));
  await page.goto(`/${AT}&l=quakes`);
  await expect(page.getByText('Готовим карту')).toBeVisible();
  const box = (await page.locator('#map').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  go();
  await ready(page);
  await expect(page.locator('#map > .jm-tip')).toHaveText('Сильный толчок', { timeout: 10_000 });
});

test('a mark opens its card, a group comes apart', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  await page.goto(`/${AT}&l=quakes`);
  await ready(page);
  await expect.poll(() => fake.objects.length).toBe(1);
  await page.waitForTimeout(700);
  const box = (await page.locator('#map').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await expect(page.locator('#map > .jm-tip')).toHaveText('Сильный толчок');
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(page).toHaveURL(/so=quakes\/us\/7000/);
  await expect(sheet(page).getByRole('heading', { name: 'Сильный толчок' })).toBeVisible();
  await expect(sheet(page)).toContainText('Землетрясения, Сильные');
  await expect(sheet(page)).toContainText(/Глубина\s*12,5\sкм/);
  // A code of the source is told in words.
  await expect(sheet(page)).toContainText('рассеянная облачность');
  await expect(sheet(page)).not.toContainText('SCT040');
  await expect(sheet(page)).toContainText(/12\sминут назад/);
  await expect(sheet(page)).toContainText('Сейсмическая служба');
  await expect(sheet(page).getByRole('link', { name: 'CC-BY-4.0' })).toHaveAttribute('href', 'https://example.org/licence');
  await sheet(page).getByRole('button', { name: 'Маршрут сюда' }).click();
  await expect(page).toHaveURL(/p=route&via=;43\.2389,76\.9455/);
  await expect(page).toHaveURL(/l=quakes/);

  await page.goto(`/${AT}&l=education&p=layers`);
  await settings(page, 'Образование').click();
  await sheet(page).getByRole('button', { name: /^Группа/ }).click();
  await expect(page).toHaveURL(/at=43\.24\d*,76\.95\d*,1[5-8]/);
});

test('groups of all layers are one ring, which tells what it is made of and comes closer', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  // The groups of the fake server, from the middle of the map at zoom 14.
  const over = async () => {
    const box = (await page.locator('#map').boundingBox())!;
    return [box.x + box.width / 2 + 291, box.y + box.height / 2 - 115] as const;
  };
  const card = page.locator('#map > .jm-tip');
  await page.goto(`/${AT}&l=education`);
  await ready(page);
  await expect.poll(() => fake.objects.length).toBe(1);
  await page.waitForTimeout(700);
  await page.mouse.move(...(await over()));
  await expect(card).toContainText(/Образование: 37\sобъектов/);
  await expect(card.locator('li')).toHaveText([/Школы20\D*54\s%/, /12\D*32\s%/, /4\D*11\s%/, /Другое1\D*3\s%/]);

  await page.mouse.move(0, 0);
  await page.goto(`/${AT}&l=education,food`);
  await expect.poll(() => fake.objects.at(-1)?.get('layers')).toMatch(/food/);
  expect(fake.objects.at(-1)!.get('among'), 'the grid does not grow with the layers').toBe('1');
  await page.waitForTimeout(700);
  await page.mouse.move(...(await over()));
  await expect(card).toContainText(/74\sобъекта/);
  await expect(card.locator('li')).toHaveCount(2);
  await page.mouse.click(...(await over()));
  await expect(page).toHaveURL(/at=43\.24\d*,76\.9[56]\d*,1[5-8]/);
});

test('an earthquake has a title in the language of the reader, a distance that is ours and the words of the source', async ({ page }) => {
  const fake = new FakeLayers();
  fake.layers.find((l) => l.id === 'quakes')!.same_event = 'earthquakes';
  await fake.install(page);
  let asked = '';
  let hits: object[] = [{ id: 'n1', class: 'village', name: 'Бесағаш', address: null, position: [77, 43.3], bbox: null, distance: 8123, score: 1 }];
  await page.route('**/api/v1/reverse?*', (r) => ((asked = r.request().url()), r.fulfill({ json: { hits } })));
  await page.goto(`/${AT}&l=quakes`);
  await ready(page);
  await expect.poll(() => fake.objects.length).toBe(1);
  await page.waitForTimeout(700);
  const box = (await page.locator('#map').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await expect(page.locator('#map > .jm-tip')).toHaveText('Землетрясение, магнитуда сильные');
  await page.goto(`/${AT}&l=quakes&so=quakes/us/7000`);
  await expect(sheet(page).getByRole('heading', { level: 2 })).toHaveText(/^Землетрясение \d/);
  await expect(sheet(page)).toContainText(/Название в источнике\s*Сильный толчок/);
  await expect(sheet(page)).toContainText(/Ближайший населённый пункт\s*Бесағаш, 8,1\sкм\s*Расчёт Jafari Maps/);
  expect(asked).toContain('kind=settlement');
  // An older server does not know the question: a shop next door is not a settlement.
  hits = [{ ...hits[0], class: 'shop' }];
  await page.reload();
  await expect(sheet(page)).toContainText('Название в источнике');
  await page.waitForTimeout(500);
  await expect(sheet(page)).not.toContainText('Ближайший населённый пункт');
});

test('the state of the data is said in words, a forecast is called a forecast', async ({ page }) => {
  await new FakeLayers().install(page);
  await page.goto(`/${AT}&p=layers`);
  await expect(theme(page, 'Погода в аэропортах')).toHaveAccessibleDescription(/Устарело/);
  await expect(theme(page, 'Качество воздуха')).toHaveAccessibleDescription(/Источник недоступен/);
  await expect(theme(page, 'Камеры на дорогах')).toHaveAccessibleDescription(/Данных нет/);
  await expect(theme(page, 'Паводки')).toHaveAccessibleDescription(/прогноз/);
  await expect(theme(page, 'Камеры на дорогах')).toBeDisabled();
  await expect(theme(page, 'Камеры платных дорог')).toHaveCount(0);
  await expect(sheet(page)).not.toContainText('Камеры платных дорог');
  await sheet(page).getByRole('button', { name: 'Не подключены: 1' }).click();
  await expect(sheet(page)).toContainText('Нужно согласие владельца данных');
  await expect(sheet(page)).toContainText('Нужно письменное согласие оператора.');
  await settings(page, 'Паводки').click();
  await expect(sheet(page)).toContainText(/Прогноз на .*\(через 3\sчаса\), обновлено 50\sминут назад/);
  await expect(sheet(page)).toContainText('Высокий риск');
  await settings(page, 'Землетрясения').click();
  await expect(sheet(page)).toContainText(/Наблюдение: .*\(12\sминут назад\), обновлено 4\sминуты назад/);
  await expect(sheet(page)).toContainText('Актуально');
  await expect(page.locator('body')).not.toContainText(/реальном времени/i);
});

test('a layer that is not drawn from here says so and helps', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  await page.goto(`/#at=43.2389,76.9455,12&p=layers&l=transit`);
  await ready(page);
  const row = sheet(page).locator('.theme', { hasText: 'Общественный транспорт' });
  await expect(row).toContainText('Приблизьте карту');
  expect(fake.objects).toHaveLength(0);
  await row.getByRole('button', { name: 'Приблизить' }).click();
  await expect.poll(() => fake.objects.length).toBe(1);
  await expect(row).not.toContainText('Приблизьте карту');
});

test('no more than twelve at once, with a reason', async ({ page }) => {
  const fake = new FakeLayers();
  fake.layers.push(...Array.from({ length: 13 }, (_, i) => ({ ...fake.layers[2]!, id: `more${i}`, names: { ru: `Слой ${i}` } })));
  await fake.install(page);
  await page.goto(`/${AT}&p=layers&l=${Array.from({ length: 12 }, (_, i) => `more${i}`).join(',')}`);
  await expect(sheet(page)).toContainText('Включено: 12');
  await theme(page, 'Слой 12').click();
  await expect(page.locator('.jm-toaster')).toContainText('не больше 12 слоёв');
  await expect(theme(page, 'Слой 12')).not.toBeChecked();
  await theme(page, 'Леса').click();
  await expect(theme(page, 'Леса'), 'the map itself is not counted').not.toBeChecked();
});

test('objects are asked for again only when their version changes; without the server the old ones stay', async ({ page }) => {
  await page.clock.install();
  const fake = new FakeLayers();
  await fake.install(page);
  await page.goto(`/${AT}&p=layers&l=quakes,education`);
  await expect.poll(() => fake.objects.length).toBe(1);
  await page.clock.fastForward(61_000);
  await expect.poll(() => fake.catalogs).toBeGreaterThanOrEqual(2);
  await page.clock.runFor(1000);
  expect(fake.objects).toHaveLength(1);

  fake.layers = fake.layers.map((l) => (l.id === 'quakes' ? { ...l, version: '2' } : l));
  await page.clock.fastForward(61_000);
  await expect.poll(() => fake.objects.length).toBe(2);
  expect(fake.objects[1]!.get('layers'), 'only the changed layer').toBe('quakes');

  fake.offline = true;
  await page.clock.fastForward(61_000);
  await expect(sheet(page)).toContainText('На карте прежние данные');
  await settings(page, 'Землетрясения').click();
  await expect(sheet(page).getByRole('button', { name: /Сильный толчок/ })).toBeVisible();
  fake.offline = false;
  await page.clock.fastForward(61_000);
  await expect(sheet(page)).not.toContainText('На карте прежние данные');
});

test('layers with the same events tell each other what is on the map', async ({ page }) => {
  const fake = new FakeLayers();
  const quakes = fake.layers.find((l) => l.id === 'quakes')!;
  quakes.same_event = 'earthquakes';
  fake.layers.push({ ...quakes, id: 'tremors', names: { ru: 'Толчки', kk: 'Толчки', en: 'Tremors' }, source: { ...(quakes.source as object), id: 'tremors' }, version: '1' });
  await fake.install(page);
  await page.goto(`/${AT}&p=layers&l=quakes:strong,food`);
  await ready(page);
  await expect.poll(() => fake.objects.length).toBe(1);
  expect(fake.objects[0]!.get('with')).toBeNull();
  // The second layer changes what the first one has to show: both are asked for, together.
  await theme(page, 'Толчки').click();
  await expect.poll(() => fake.objects.at(-1)!.get('layers')).toContain('tremors');
  expect(fake.objects.at(-1)!.get('layers')).toContain('quakes:strong');
  expect(fake.objects.at(-1)!.get('with')).toBeNull();
  // A filter parts the requests: then each names the other one.
  await settings(page, 'Толчки').click();
  await sheet(page).getByRole('searchbox', { name: /Найти в слое/ }).fill('первый');
  const besides = () => fake.objects.filter((p) => p.get('with')).map((p) => [p.get('layers'), JSON.parse(p.get('with')!)]);
  await expect.poll(besides).toContainEqual(['tremors', [{ layer: 'quakes', categories: ['strong'], q: '' }]]);
  await expect.poll(besides).toContainEqual(['quakes:strong', [{ layer: 'tremors', categories: [], q: 'первый' }]]);
});

test('a camera: its picture with a time, and an honest word when there is none', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  await page.goto(`/${AT}&so=cameras/cam1`);
  await expect(sheet(page).getByRole('img', { name: 'Кадр камеры: Камера на перевале' })).toBeVisible();
  await expect(sheet(page)).toContainText(/Кадр получен: .*2\sминуты назад/);
  await expect(sheet(page).getByRole('link', { name: 'roads.example.kz' })).toHaveAttribute('href', 'https://roads.example.kz/cam1');
  fake.camera = 'down';
  await sheet(page).getByRole('button', { name: 'Обновить кадр' }).click();
  await expect(sheet(page)).toContainText('Камера сейчас недоступна');
  await page.goto(`/${AT}&so=quakes/gone`);
  await expect(sheet(page)).toContainText('Этого объекта больше нет');
});

test('sources of the layers are credited on the map, pictures come from the own server', async ({ page }) => {
  const fake = new FakeLayers();
  await fake.install(page);
  await page.goto(`/#at=45,72,5&l=floods`);
  await ready(page);
  await expect(page.locator('.credit')).toContainText('Паводки, служба наблюдений');
  await expect.poll(() => fake.pictures).toBeGreaterThan(0);
  await page.goto(`/#at=45,72,5&l=floods,weather,quakes`);
  await page.locator('.credit').getByRole('link', { name: /^Источники: [34]$/ }).click();
  await expect(sheet(page).locator('#layer-credit')).toContainText('Землетрясения, служба наблюдений');
});

for (const colorScheme of THEMES)
  test(`layers look right: ${colorScheme}`, async ({ browser }) => {
    test.setTimeout(400_000);
    for (const [width, height] of [...SIZES, [1440, 900]] as const) {
      const context = await browser.newContext({ colorScheme, viewport: { width, height }, locale: 'ru-RU', reducedMotion: 'reduce' });
      const page = await context.newPage();
      await new FakeLayers().install(page);
      await page.goto(`/${AT}&p=layers&l=education,food,quakes`);
      await ready(page);
      await expect(sheet(page).locator('.theme')).toHaveCount(13);
      if (width < 720) await sheet(page).getByRole('button', { name: 'Развернуть лист' }).click();
      await look(page, 'layers');
      await settings(page, 'Образование').click();
      await expect(sheet(page).getByRole('button', { name: /^Первый/ })).toBeVisible();
      await look(page, 'layers-open');
      await settings(page, 'Паводки').click();
      await settings(page, 'Паводки').scrollIntoViewIfNeeded();
      await look(page, 'layers-raster');
      await page.evaluate((h) => (location.hash = h), `${AT}&l=education,food,quakes&so=quakes/us/7000`);
      await expect(sheet(page)).toContainText('Магнитуда');
      await look(page, 'thing');
      await page.evaluate((h) => (location.hash = h), `${AT}&so=cameras/cam1`);
      await expect(sheet(page).getByRole('img', { name: /Кадр камеры/ })).toBeVisible();
      await look(page, 'camera');
      await context.close();
    }
  });

test('six tools fit at every width in every language', async ({ page }) => {
  await page.goto(`/${AT}`);
  await ready(page);
  for (const language of ['Қазақша', 'English', 'Русский']) {
    await page.setViewportSize({ width: 1600, height: 800 });
    await page.locator('.quick').getByRole('combobox').click();
    await page.getByRole('option', { name: language }).click();
    for (const width of [320, 360, 390, 719, 720, 768, 860, 1024, 1140, 1260, 1360, 1480, 1600]) {
      await page.setViewportSize({ width, height: 800 });
      const wrong = await page.evaluate(() => {
        const box = (q: string) => document.querySelector(q)!.getBoundingClientRect();
        const [tools, search] = [box('.tools'), box('.search')];
        const out: string[] = [];
        if (tools.bottom > search.top && search.bottom > tools.top && tools.right > search.left - 8) out.push(`tools ${Math.round(tools.right)} over search ${Math.round(search.left)}`);
        if (Math.max(tools.right, search.right) > innerWidth) out.push('out of the window');
        if (innerWidth >= 720 && search.width < 190) out.push(`search ${Math.round(search.width)}`);
        for (const m of document.querySelectorAll<HTMLElement>('.modes > .mode')) {
          const s = m.querySelector('span')!;
          if (m.offsetWidth < 44 || m.offsetHeight < 44) out.push(`small ${s.textContent} ${m.offsetWidth}`);
          if (s.scrollWidth > s.clientWidth + 1 && innerWidth >= 360) out.push(`cut ${s.textContent}`);
        }
        return out;
      });
      expect(wrong, `${language} ${width}`).toEqual([]);
    }
  }
});

test.describe('a real server', () => {
  test('its catalogue is shown and counted, its objects open', async ({ page, request }) => {
    const [dataset] = await (await request.get('/api/v1/datasets')).json();
    const answer = await request.get(`/api/v1/catalog?dataset=${dataset?.id}`);
    test.skip(!answer.ok(), 'this server has no catalogue');
    const asked: string[] = [];
    page.on('request', (r) => r.url().includes('/catalog/objects') && asked.push(r.url()));
    await page.goto(`/${AT}&p=layers&l=pharmacies`);
    await ready(page);
    await expect(theme(page, 'Аптеки')).toBeChecked({ timeout: 60_000 });
    await expect(theme(page, 'Аптеки')).toHaveAccessibleDescription(/\d+\sобъект/);
    await settings(page, 'Аптеки').click();
    await expect(sheet(page)).toContainText(/На этом участке: \d+/);
    expect(asked.length).toBeGreaterThan(0);
    await expect(sheet(page).locator('.theme__more-body .row').first()).toBeVisible();
  });

  test('an earthquake of two catalogues is one mark with two reports', async ({ page, request }) => {
    const [dataset] = await (await request.get('/api/v1/datasets')).json();
    const catalog = await (await request.get(`/api/v1/catalog?dataset=${dataset?.id}`)).json();
    const [usgs, emsc] = ['usgs-earthquakes', 'emsc-earthquakes'].map((id) => catalog.layers?.find((l: { id: string }) => l.id === id));
    test.skip(!usgs?.count || !emsc?.count, 'this server has no earthquakes');
    const objects = async (layers: string) => (await (await request.get(`/api/v1/catalog/objects?layers=${layers}&bbox=46,40,88,56&zoom=17`)).json()).layers;
    const both = await objects('usgs-earthquakes,emsc-earthquakes');
    const again = both['emsc-earthquakes'].repeated ?? 0;
    expect(both['usgs-earthquakes'].total).toBe(usgs.count);
    expect(both['emsc-earthquakes'].total + again).toBe((await objects('emsc-earthquakes'))['emsc-earthquakes'].total);
    test.skip(!again, 'no event is in both catalogues now');
    for (const m of both['usgs-earthquakes'].marks) {
      const card = await (await request.get(`/api/v1/sources/usgs-earthquakes/objects/${m.id}`)).json();
      if (!card.also.length) continue;
      await page.goto(`/#at=${m.at[1]},${m.at[0]},9&l=usgs-earthquakes,emsc-earthquakes&so=usgs-earthquakes/${m.id}`);
      await ready(page);
      const other = sheet(page).getByRole('region', { name: /ЕМСЦ/ });
      await expect(other).toContainText('Магнитуда');
      await expect(other).toContainText('CC-BY-4.0');
      await expect(other.getByRole('link', { name: 'seismicportal.eu' }).first()).toHaveAttribute('href', new RegExp(`unid=${card.also[0].id}$`));
      return;
    }
    throw new Error('the marks say there are common events, the cards do not');
  });
});
