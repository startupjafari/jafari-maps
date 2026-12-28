/* Scenarios on a running Maps Server with the real Kazakhstan dataset:
 *   BASE_URL=http://127.0.0.1:9210 pnpm test:e2e
 * Places are looked up by the test, not hard-coded, unless they are as stable as Almaty. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';

const ALMATY = '#at=43.2389,76.9455,14';
const sheet = (p: Page) => p.locator('#sheet');
const field = (p: Page) => p.getByRole('combobox', { name: 'Поиск мест и адресов' });

async function ready(page: Page, hash = ALMATY) {
  await page.goto(`/${hash}`);
  await expect(page.locator('#map canvas')).toBeVisible();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
}
const at = (page: Page) => new URLSearchParams(new URL(page.url()).hash.slice(1)).get('at');

test.beforeEach(({ page }) => {
  page.on('pageerror', (e) => {
    throw e;
  });
  // The page must be self-sufficient: no request may leave our origin.
  page.on('request', (r) => {
    const u = new URL(r.url());
    if (/^https?:$/.test(u.protocol) && u.hostname !== '127.0.0.1') throw new Error(`external request: ${u.origin}`);
  });
});

test('draws the map and always credits the source', async ({ page }) => {
  await ready(page);
  const credit = page.locator('.credit').getByRole('link', { name: '© OpenStreetMap contributors' });
  await expect(credit).toBeVisible();
  await expect(credit).toHaveAttribute('href', 'https://www.openstreetmap.org/copyright');
  // Not a blank canvas: a compressed picture of one colour is tiny.
  const shot = await page.locator('#map').screenshot();
  expect(shot.length).toBeGreaterThan(40_000);
});

test('finds a place, opens its card and goes back', async ({ page }) => {
  await ready(page);
  await page.keyboard.press('/');
  await expect(field(page)).toBeFocused();
  await field(page).pressSequentially('Кок-Тобе', { delay: 30 });
  const first = page.locator('#option-0');
  await expect(first).toContainText(/к[оө][кқ].?т[оө]бе/i);
  await page.keyboard.press('Enter');
  await expect(sheet(page).locator('ul .row').first()).toBeVisible();
  const results = page.url();
  await sheet(page).locator('ul .row').first().click();
  await expect(sheet(page).getByRole('button', { name: 'В избранное' })).toBeVisible();
  await expect(sheet(page).getByText('Координаты', { exact: true })).toBeVisible();
  expect(page.url()).toMatch(/o=[nwro]\d+/);
  await page.goBack();
  await expect(sheet(page).getByRole('heading', { name: 'Кок-Тобе' })).toBeVisible();
  expect(new URL(page.url()).hash).toContain('p=search');
  expect(results).toContain('p=search');
});

test('drops answers of outdated queries', async ({ page }) => {
  await ready(page);
  let held = 0;
  await page.route('**/api/v1/search?*', async (route) => {
    // The short, early query answers last.
    if (new URL(route.request().url()).searchParams.get('q') === 'апт' && route.request().url().includes('dataset=kazakhstan')) {
      held++;
      await new Promise((r) => setTimeout(r, 1500));
    }
    await route.continue().catch(() => {});
  });
  await field(page).fill('апт');
  await expect.poll(() => held).toBe(1);
  await field(page).fill('Байконур');
  await expect(page.locator('#option-0')).toContainText(/Байконур|Байқоңыр/);
  await page.waitForTimeout(1800);
  await expect(page.locator('#option-0')).toContainText(/Байконур|Байқоңыр/);
});

test('searches a category in view, then elsewhere', async ({ page }) => {
  await ready(page);
  await field(page).click();
  await page.getByRole('button', { name: 'Аптеки' }).click();
  await expect(page.locator('#sheet ul .row')).not.toHaveCount(0);
  await expect(page.locator('.pin--dot').first()).toBeVisible();
});

test('measures distances of linked results from the linked place', async ({ page }) => {
  await ready(page, `${ALMATY}&p=search&q=${encodeURIComponent('аптека')}`);
  await expect(sheet(page).locator('.row__side').first()).toHaveText(/^\d+\sм$|^[1-9](,\d)?\sкм$/);
});

test('restores an object and the camera from a link', async ({ page }) => {
  await ready(page);
  await field(page).fill('Алматы');
  await page.locator('#option-0').click();
  await expect(sheet(page).getByRole('button', { name: 'Маршрут' })).toBeVisible();
  const title = await sheet(page).getByRole('heading', { level: 2 }).textContent();
  await page.waitForTimeout(2500);
  const [url, camera] = [page.url(), at(page)];
  await page.goto('about:blank');
  await page.goto(url);
  await expect(sheet(page).getByRole('heading', { level: 2 })).toHaveText(title!);
  await page.waitForTimeout(1500);
  expect(at(page)).toBe(camera);
});

test('builds, reorders and restores a route', async ({ page }) => {
  await ready(page, `${ALMATY}&p=route&via=43.2380,76.9450;43.2600,76.9280`);
  const options = sheet(page).getByRole('radiogroup', { name: 'Варианты' }).getByRole('radio');
  await expect(options.first()).toContainText('мин');
  await expect(sheet(page).getByText('Без учёта пробок')).toBeVisible();
  const steps = sheet(page).locator('.steps .row');
  expect(await steps.count()).toBeGreaterThan(1);
  await steps.nth(1).click();
  await expect(steps.nth(1)).toHaveAttribute('aria-current', 'step');

  const via = () => new URLSearchParams(new URL(page.url()).hash.slice(1)).get('via');
  await sheet(page).getByRole('button', { name: /Переставить точку A/ }).press('ArrowDown');
  await expect.poll(via).toBe('43.26,76.928;43.238,76.945');

  await sheet(page).getByRole('radio', { name: 'Пешком' }).click();
  await expect.poll(() => page.url()).toContain('by=foot');
  await expect(sheet(page).getByText('Время рассчитано')).toBeVisible();

  await sheet(page).getByRole('button', { name: 'Добавить точку' }).click();
  await page.locator('#map canvas').click({ position: { x: 600, y: 300 } });
  await expect(page.locator('.pin--pin')).toHaveCount(3);
  const url = page.url();
  await page.goto('about:blank');
  await ready(page, new URL(url).hash);
  await expect(page.locator('.pin--pin')).toHaveCount(3);
});

test('says honestly that there is no route', async ({ page }) => {
  // Outside the country, over the Caspian and China.
  await ready(page, '#p=route&via=43.238,76.945;41,87.2');
  await expect(sheet(page).getByText(/Маршрут не найден|Точка вне набора данных|Для этого места нет данных о дорогах/).first()).toBeVisible();
});

for (const [locale, sea, slow, again] of [
  ['ru-RU', /Для этого места нет данных о дорогах.*Это море или страна, которая не установлена/s, 'Маршрут считается слишком долго', 'Повторить'],
  ['kk-KZ', /Бұл жер үшін жол деректері жоқ.*теңіз немесе орнатылмаған/s, 'Бағытты есептеу тым ұзаққа созылды', 'Қайталау'],
  ['en-GB', /There is no road data for this place.*It is the sea, or a country that is not installed/s, 'The route takes too long to calculate', 'Try again'],
] as const)
  test.describe(locale, () => {
    test.use({ locale });
    test('a point at sea and a long calculation are not "no route"', async ({ page }) => {
      let [asked, answer] = [0, [404, 'no_routing_data'] as [number, string]];
      await page.route('**/*.wasm', (r) => r.abort());
      await page.route(/\/api\/v1\/route(\?|$)/, (r) => {
        asked += 1;
        return r.fulfill({ status: answer[0], headers: { 'retry-after': '1' }, json: { error: { code: answer[1], message: '' } } });
      });
      await page.goto('/#p=route&via=43.238,76.945;42,50.5');
      await expect(sheet(page)).toContainText(sea);
      answer = [503, 'timeout'];
      await page.reload();
      await expect(sheet(page).locator('.jm-state')).toContainText(slow);
      // By the third time the server has read the roads of a long way (getRoute); after that only the reader repeats it.
      await page.waitForTimeout(3000);
      expect(asked).toBe(4);
      await sheet(page).getByRole('button', { name: again }).click();
      await expect.poll(() => asked).toBe(7);
    });
  });

test('answers "what is here" on right click', async ({ page }) => {
  await ready(page);
  await page.locator('#map canvas').click({ button: 'right', position: { x: 500, y: 400 } });
  await expect(sheet(page).getByRole('button', { name: 'Отсюда' })).toBeVisible();
  await expect(sheet(page).locator('ul .row').first()).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(sheet(page)).toBeHidden();
});

test('measures distance and area', async ({ page }) => {
  await ready(page, `${ALMATY}&p=measure`);
  for (const [x, y] of [[500, 300], [800, 300], [800, 600], [500, 600]] as const) {
    await page.locator('#map canvas').click({ position: { x, y } });
    // Slower than a double click, which zooms.
    await page.waitForTimeout(400);
  }
  await expect(sheet(page).locator('.figure')).toContainText('км');
  await sheet(page).getByRole('radio', { name: 'Площадь' }).click();
  // 300 px at zoom 14: a square with a side of about 1 044 m at this latitude.
  const text = (await sheet(page).locator('.figure strong').textContent())!;
  expect(Number(text.replace(/[^\d,]/g, '').replace(',', '.'))).toBeCloseTo(1.09, 1);
});

test('keeps places in the browser and says so', async ({ page }) => {
  await ready(page, `${ALMATY}&here=43.2389,76.9455`);
  await sheet(page).getByRole('button', { name: 'В избранное' }).click();
  await expect(sheet(page).getByRole('button', { name: 'В избранном' })).toBeVisible();
  await page.locator('#mode-places').click();
  await expect(sheet(page).getByText('Места хранятся только в этом браузере')).toBeVisible();
  await expect(sheet(page).locator('.item')).toHaveCount(1);
  await page.reload();
  await expect(sheet(page).locator('.item')).toHaveCount(1);
  await sheet(page).getByRole('button', { name: /^Удалить/ }).press('Enter');
  await expect(sheet(page).locator('.item')).toHaveCount(0);
  // The button went away with its row: the keyboard is still in the sheet.
  await expect.poll(() => page.evaluate(() => !!document.activeElement?.closest('#sheet'))).toBe(true);
  await page.getByRole('button', { name: 'Вернуть', exact: true }).click();
  await expect(sheet(page).locator('.item')).toHaveCount(1);
});

test('imports, restyles and exports a layer', async ({ page }) => {
  await ready(page, `${ALMATY}&p=places`);
  const gpx = '<gpx xmlns="http://www.topografix.com/GPX/1/1"><trk><name>T</name><trkseg><trkpt lat="43.23" lon="76.92"/><trkpt lat="43.25" lon="76.96"/></trkseg></trk></gpx>';
  const input = page.locator('input[type=file]');
  await input.setInputFiles({ name: 'Прогулка.gpx', mimeType: 'application/gpx+xml', buffer: Buffer.from(gpx) });
  await expect(sheet(page).locator('.layer')).toContainText('Прогулка');
  await input.setInputFiles({ name: 'evil.kml', mimeType: 'text/xml', buffer: Buffer.from('<!DOCTYPE k [<!ENTITY a "b">]><kml/>') });
  await expect(page.getByText('Файл повреждён или записан с ошибкой')).toBeVisible();
  await sheet(page).getByRole('button', { name: 'Скачать' }).click();
  await page.getByRole('combobox', { name: 'Формат' }).click();
  await page.getByRole('option', { name: 'KML' }).click();
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('dialog').getByRole('button', { name: 'Скачать' }).click()]);
  expect(file.suggestedFilename()).toBe('Прогулка.kml');
  await page.reload();
  await expect(sheet(page).locator('.layer')).toHaveCount(1);
  await sheet(page).locator('.layer').getByRole('button', { name: 'Удалить' }).press('Enter');
  await page.getByRole('alertdialog').getByRole('button', { name: 'Удалить' }).press('Enter');
  await expect(sheet(page).locator('.layer')).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => !!document.activeElement?.closest('#sheet'))).toBe(true);
});

test('two points of an area are not saved as a line', async ({ page }) => {
  await ready(page, `${ALMATY}&p=measure`);
  const save = sheet(page).getByRole('button', { name: 'Сохранить слой' });
  for (let i = 0; i < 2; i++) await sheet(page).getByRole('button', { name: 'Точка в центре' }).click();
  await expect(save).toBeEnabled();
  await sheet(page).getByRole('radio', { name: 'Площадь' }).click();
  await expect(save).toBeDisabled();
});

test('a slow server: what is awaited is said, the interface answers at once', async ({ page }) => {
  await page.route('**/api/v1/search?*', async (r) => {
    await new Promise((f) => setTimeout(f, 2500));
    await r.continue().catch(() => {});
  });
  await ready(page, ALMATY);
  await field(page).fill('аптека');
  await expect(sheet(page).getByRole('status', { name: 'Загрузка' })).toBeVisible({ timeout: 2000 });
  // A new word does not wait for the old answer.
  await field(page).fill('абая');
  await expect(sheet(page).getByRole('option').first()).toContainText(/абая/i);
});

test('switches language and theme without a reload', async ({ page }) => {
  await ready(page);
  await page.getByRole('combobox', { name: 'Язык' }).click();
  await page.getByRole('option', { name: 'Қазақша' }).click();
  await expect(page.locator('#mode-route')).toHaveText('Бағыт');
  await expect(page.locator('html')).toHaveAttribute('lang', 'kk');
  await page.locator('#mode-view').hover();
  await page.locator('#styles').getByRole('radio', { name: 'Ашық' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.reload();
  await expect(page.locator('#mode-route')).toHaveText('Бағыт');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
});

test('reports a lost connection and recovers', async ({ page, context }) => {
  await ready(page);
  await context.setOffline(true);
  await expect(page.getByText('Нет связи с сервером').first()).toBeVisible();
  await field(page).fill('аптека');
  await expect(sheet(page).getByRole('button', { name: 'Повторить' })).toBeVisible();
  await context.setOffline(false);
  await sheet(page).getByRole('button', { name: 'Повторить' }).click();
  await expect(page.locator('#option-0')).toBeVisible();
});

for (const [locale, panel] of [['ru-RU', 'about'], ['kk-KZ', 'about'], ['en-US', 'about'], ['kk-KZ', 'places'], ['kk-KZ', 'search']] as const)
  test.describe(`${locale} ${panel}`, () => {
    test.use({ locale });
    test('islands never overlap at any width', async ({ page }) => {
      // Layout only: without the engine a resize does not wait for a drawn frame.
      await page.route('**/*.wasm', (r) => r.abort());
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.goto(`/${ALMATY}&p=${panel}`);
      await expect(page.locator('html')).toHaveAttribute('lang', locale.slice(0, 2));
      await expect(page.locator('#mode-about')).toBeVisible();
      await expect(sheet(page)).toBeVisible();
      const bad: string[] = [];
      for (let width = 720; width <= 1920; width += 20) {
        await page.setViewportSize({ width, height: 800 });
        bad.push(
          ...(await page.evaluate(async () => {
            // The sheet learns the new width of the field with the next frame.
            for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
            const seen = [...document.querySelectorAll('.console__mark, .mode, .quick .jm-select, .search, .controls, .credit, .sheet')]
              .map((e) => ({ e, r: e.getBoundingClientRect() }))
              .filter((x) => x.r.width > 0 && x.e.checkVisibility({ visibilityProperty: true }));
            const zoom = document.querySelector('.controls')!.getBoundingClientRect();
            if (Math.abs(innerWidth - zoom.right - 12) > 0.5 || Math.abs(document.querySelector('.stage')!.clientHeight - zoom.bottom - 52) > 1) return [`${innerWidth}: the zoom buttons moved to ${zoom.right}, ${zoom.bottom}`];
            const right = document.querySelector('.sheet[data-side=right]')?.getBoundingClientRect();
            const field = document.querySelector('.search')!.getBoundingClientRect();
            if (right && field.width >= 320 && Math.abs(right.left - field.left) + Math.abs(right.right - field.right) > 1) return [`${innerWidth}: the sheet is ${right.width} wide, the field ${field.width}`];
            return seen.flatMap((a, i) =>
              seen
                .slice(i + 1)
                .filter((b) => a.r.right > b.r.left + 0.5 && b.r.right > a.r.left + 0.5 && a.r.bottom > b.r.top + 0.5 && b.r.bottom > a.r.top + 0.5)
                .map((b) => `${innerWidth}: ${a.e.className} / ${b.e.className}`),
            );
          })),
        );
      }
      expect(bad).toEqual([]);
    });
  });

test('every tool uses the whole height and shows everything at once', async ({ page }) => {
  await page.route('**/*.wasm', (r) => r.abort());
  await page.setViewportSize({ width: 1440, height: 930 });
  await page.goto(`/${ALMATY}`);
  for (const id of ['route', 'places', 'measure', 'about']) {
    await page.locator(`#mode-${id}`).click();
    await expect(page.locator(`#mode-${id}`)).toHaveAttribute('aria-expanded', 'true');
    await expect(sheet(page).locator('h3').first()).toBeVisible();
    await expect(page.locator('.jm-skeleton')).toHaveCount(0);
    await expect.poll(async () => (await sheet(page).boundingBox())!.y, { message: id }).toBe(80);
    const box = (await sheet(page).boundingBox())!;
    expect(box.y + box.height, id).toBeCloseTo(930 - 12, 0);
    // On the map of the world it has the list of countries, and that may be long.
    if (id === 'about' && (await sheet(page).locator('.countries').count())) continue;
    expect(await page.locator('.sheet__body').evaluate((e) => e.scrollHeight - e.clientHeight), id).toBeLessThanOrEqual(0);
  }
});

for (const locale of ['ru-RU', 'kk-KZ'])
  test.describe(locale, () => {
    test.use({ locale });
    test('the credit of many sources and layers names what it must and stays small', async ({ page }) => {
      await page.route('**/*.wasm', (r) => r.abort());
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await new FakeLayers().install(page);
      // Whatever this server has: the line is tested at its longest, with all three sources that must be named.
      const must = [['© OpenStreetMap contributors', 'https://www.openstreetmap.org/copyright'], ['Overture Maps Foundation', 'https://docs.overturemaps.org/attribution/'], ['Copernicus WorldDEM-30', 'https://example.org/terrain']];
      const more = [...must, ['© Unicode, Inc. (CLDR)', 'https://www.unicode.org/license.txt'], ['Wikidata', 'https://www.wikidata.org/'], ['GeoNames', 'https://www.geonames.org/about.html'], ['Another owner of data', 'https://example.org/']];
      await page.route('**/api/v1/datasets', async (r) => {
        const res = await r.fetch();
        const list = await res.json();
        for (const d of list) {
          d.attribution = [...d.attribution, ...more.filter(([text]) => !d.attribution.some((a: { text: string }) => a.text === text)).map(([text, url]) => ({ text, url }))];
          d.terrain ??= { max_zoom: 11 };
        }
        await r.fulfill({ json: list });
      });
      const credit = page.locator('.credit');
      for (const layers of ['', '&l=floods,weather,quakes']) {
        await page.setViewportSize({ width: 390, height: 800 });
        await page.goto(`/${ALMATY}&p=measure${layers}`);
        await page.reload();
        await expect(credit.getByRole('link', { name: /: \d$/ })).toBeVisible();
        for (const width of [320, 360, 390, 719, 720, 800, 859, 860, 1000, 1139, 1140, 1280, 1440, 1920]) {
          await page.setViewportSize({ width, height: 800 });
          await page.evaluate(() => new Promise((f) => requestAnimationFrame(() => requestAnimationFrame(f))));
          for (const name of ['© OpenStreetMap contributors', 'Overture Maps', 'Copernicus DEM © DLR, Airbus']) await expect(credit.getByRole('link', { name })).toBeInViewport({ ratio: 1 });
          await expect(credit).not.toContainText(/Unicode|Wikidata/);
          const [c, s] = [(await credit.boundingBox())!, (await sheet(page).boundingBox())!];
          const where = `${layers} ${width}`;
          expect(c.height, where).toBeLessThanOrEqual(width < 720 ? 40 : 46);
          expect(c.x >= s.x + s.width || c.y >= s.y + s.height || c.y + c.height <= s.y, where).toBe(true);
          if (width < 720) expect(c.y + c.height, where).toBeLessThanOrEqual((await page.locator('.quick').boundingBox())!.y);
        }
      }
      // The whole list is one press away.
      await credit.getByRole('link', { name: /: \d$/ }).click();
      await expect(sheet(page)).toContainText('Wikidata');
      await expect(sheet(page)).toContainText('GeoNames');
      await expect(sheet(page).locator('#layer-credit')).toBeInViewport();
    });
  });

test('the credit and the scale stay in sight beside the tools', async ({ page }) => {
  for (const width of [1140, 1280, 1440, 1920]) {
    await page.setViewportSize({ width, height: 900 });
    await ready(page, `${ALMATY}&p=layers`);
    await expect.poll(async () => (await sheet(page).boundingBox())!.y).toBe(80);
    const tools = (await sheet(page).boundingBox())!;
    const credit = (await page.locator('.credit').boundingBox())!;
    const apart = credit.x >= tools.x + tools.width || credit.y >= tools.y + tools.height;
    expect(apart, String(width)).toBe(true);
    expect(credit.y + credit.height, String(width)).toBeLessThanOrEqual(900);
  }
});

test('the map stays still when panels open and close', async ({ page }) => {
  // A saved place is drawn as a marker: it shows where the map really is.
  await ready(page, `${ALMATY}&here=43.2389,76.9455`);
  await sheet(page).getByRole('button', { name: 'В избранное' }).click();
  await sheet(page).getByRole('button', { name: 'Закрыть' }).click();
  const pin = page.locator('.pin--place');
  await expect(pin).toHaveCount(1);
  const centre = () => page.locator('.position').textContent();
  const [at0, pin0] = [await centre(), await pin.boundingBox()];
  let compared = 0;
  for (const id of ['route', 'places', 'measure', 'about', 'about', 'search']) {
    if (id === 'search') await field(page).click();
    else await page.locator(`#mode-${id}`).click();
    await page.waitForTimeout(700);
    expect(await centre(), id).toBe(at0);
    // Some tools put the saved places away while they work.
    if (await pin.count()) {
      expect(await pin.boundingBox(), id).toEqual(pin0);
      compared++;
    }
  }
  expect(compared).toBeGreaterThan(2);
});

test('a point off the screen comes to the middle of the free part, also on a turned map', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await ready(page, '#at=43.2380,76.9450,15,40&here=43.3000,77.0500');
  const pin = page.locator('.pin--pin');
  const box = (await sheet(page).boundingBox())!;
  await expect
    .poll(async () => {
      const p = (await pin.boundingBox())!;
      return Math.hypot(p.x + p.width / 2 - (box.x + box.width + page.viewportSize()!.width) / 2, p.y + p.height - page.viewportSize()!.height / 2);
    }, { timeout: 60_000 })
    .toBeLessThan(6);
});

test.describe('phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  test('drags the sheet between its stops and closes it', async ({ page }) => {
    await ready(page, `${ALMATY}&p=about`);
    const top = async () => (await sheet(page).boundingBox())!.y;
    await page.waitForTimeout(500);
    const half = await top();
    expect((await field(page).boundingBox())!.height).toBeGreaterThanOrEqual(42);
    const drag = async (dy: number) => {
      const y = (await top()) + 40;
      await page.mouse.move(120, y);
      await page.mouse.down();
      for (let i = 1; i <= 10; i++) {
        await page.mouse.move(120, y + (dy * i) / 10);
        await page.waitForTimeout(30);
      }
      await page.mouse.up();
      await page.waitForTimeout(400);
    };
    await drag(-300);
    expect(await top()).toBeLessThan(half - 150);
    // The credit is above even a full sheet.
    const credit = (await page.locator('.credit a').first().boundingBox())!;
    expect(credit.y + credit.height).toBeLessThanOrEqual(await top());
    await drag(700);
    await expect(sheet(page)).toBeHidden();
  });
});

for (const width of [320, 390])
  test.describe(`${width} px`, () => {
    test.use({ viewport: { width, height: 844 }, hasTouch: true, isMobile: true });
    test('the credit, the scale, the buttons and the sheet keep apart', async ({ page }) => {
      await page.route('**/*.wasm', (r) => r.abort());
      await page.emulateMedia({ reducedMotion: 'reduce' });
      const bad: string[] = [];
      for (const panel of ['', 'layers', 'route', 'about']) {
        await page.goto(`/${ALMATY}${panel && `&p=${panel}`}`);
        await page.reload();
        await expect(page.locator('.credit a').first()).toBeVisible();
        if (panel) await expect(sheet(page)).toBeVisible();
        await page.waitForTimeout(400);
        bad.push(
          ...(await page.evaluate((panel) => {
            const seen = ['.credit', '.scale', '.controls', '.quick', '#sheet', '.console'].flatMap((q) => {
              const e = document.querySelector(q);
              return e ? [{ q, r: e.getBoundingClientRect() }] : [];
            });
            const out = seen.flatMap((a, i) =>
              seen
                .slice(i + 1)
                .filter((b) => a.r.right > b.r.left + 0.5 && b.r.right > a.r.left + 0.5 && a.r.bottom > b.r.top + 0.5 && b.r.bottom > a.r.top + 0.5)
                .map((b) => `${panel}: ${a.q} / ${b.q}`),
            );
            // Names of the map must not shine through the credit.
            const [, alpha] = getComputedStyle(document.querySelector('.credit')!).backgroundColor.match(/[,/]\s*([\d.]+)\)$/) ?? [];
            if (getComputedStyle(document.querySelector('.credit')!).backgroundColor.startsWith('rgba') && Number(alpha) < 1) out.push('the credit is translucent');
            return out;
          }, panel)),
        );
      }
      expect(bad).toEqual([]);
    });
  });

test('a long list of results scrolls to its end without a button', async ({ page }) => {
  await page.goto(`/${ALMATY}&p=search&q=${encodeURIComponent('Банкомат')}`);
  const rows = sheet(page).locator('.list .row');
  await expect.poll(() => rows.count()).toBeGreaterThan(100);
  await expect(sheet(page).getByRole('button', { name: 'Показать ещё' })).toHaveCount(0);
  const ids = await rows.allInnerTexts();
  await expect(sheet(page).locator('.sheet__title')).toContainText(ids.length === 200 ? 'Показаны первые 200' : String(ids.length));
  await expect(rows.last()).not.toBeInViewport();
  await sheet(page).locator('.sheet__body').hover();
  await page.mouse.wheel(0, 60_000);
  await expect(rows.last()).toBeInViewport();
});
