/* The Moon beside the Earth: the way there and back, the layers with their numbers, the measuring, the cards. All answers are made in
 * fake-planet.ts; the same screens over the real dataset are checked where it is installed. */
import { expect, type Page, test } from '@playwright/test';
import { FakePlanet, type Json } from './fake-planet';
import { look } from './look';

const WIDE = [1920, 1080] as const;
const PHONE = [390, 844] as const;
const sheet = (p: Page) => p.locator('#sheet');

async function open(page: Page, hash = 'body=moon', fake = new FakePlanet(), size: readonly [number, number] = WIDE) {
  await page.setViewportSize({ width: size[0], height: size[1] });
  await fake.install(page);
  await page.goto(`/#${hash}`);
  if (fake.installed && hash.startsWith('body')) await ready(page);
  return fake;
}
async function ready(page: Page) {
  await expect(page.locator('#map canvas')).toBeVisible();
  await expect(page.locator('.body-veil')).toHaveCount(0);
}
/** Writes down the calls of docs/MOON.md §5 that the page makes, and lets them through. */
async function withCalls(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { calls: [string, unknown][] };
    w.calls = [];
    // `able` of features/planet/sdk.ts takes each of them bound to its map.
    const names = new Set(['setSunVector', 'setReliefShadows', 'setBodyInSky', 'flight']);
    const bind = Function.prototype.bind;
    Function.prototype.bind = function (this: (...a: unknown[]) => unknown, to: unknown, ...more: unknown[]) {
      const real = Reflect.apply(bind, this, [to, ...more]) as (...a: unknown[]) => unknown;
      const { name } = this;
      if (!names.has(name) || typeof (to as { easeTo?: unknown } | null)?.easeTo !== 'function') return real;
      return (...a: unknown[]) => (w.calls.push([name, JSON.parse(JSON.stringify(a))]), real(...a));
    };
  });
}
const calls = (page: Page, name: string) => page.evaluate((n) => (window as unknown as { calls: [string, unknown[]][] }).calls.filter(([k]) => k === n).map(([, a]) => a), name);

/** Islands, sheets and plates that lie on one another. */
const overlaps = (page: Page) =>
  page.evaluate(() => {
    const parts = ['.tools', '.search', '#sheet', '.overs', '.controls__group', '.credit', '.stage > .scale', '.stage > .quick']
      .flatMap((s) => [...document.querySelectorAll<HTMLElement>(s)].map((e) => [s, e] as const))
      .filter(([, e]) => e.checkVisibility({ visibilityProperty: true }) && e.getBoundingClientRect().width > 0);
    const bad: string[] = [];
    for (const [i, [a, x]] of parts.entries())
      for (const [b, y] of parts.slice(i + 1)) {
        if (x.contains(y) || y.contains(x)) continue;
        const [p, q] = [x.getBoundingClientRect(), y.getBoundingClientRect()];
        if (Math.min(p.right, q.right) - Math.max(p.left, q.left) > 1 && Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) > 1) bad.push(`${a} × ${b}`);
      }
    for (const [s, e] of parts) {
      const r = e.getBoundingClientRect();
      if (r.left < -1 || r.right > innerWidth + 1 || r.top < -1 || r.bottom > innerHeight + 1) bad.push(`${s} outside`);
    }
    // Words of a button that do not fit into it.
    for (const e of document.querySelectorAll<HTMLElement>('.modes > .mode > span')) if (e.checkVisibility() && e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).clipPath === 'none') bad.push(`cut: ${e.textContent}`);
    return bad;
  });
/** Until the islands and the sheet stand still: on the way to its place a sheet does pass over them. */
async function still(page: Page) {
  let before = '';
  for (let i = 0; i < 30; i++) {
    const now = await page.evaluate(() => JSON.stringify([...document.querySelectorAll('.tools, .search, #sheet, .controls, .credit, .overs')].map((e) => e.getBoundingClientRect())));
    if (now === before) return;
    before = now;
    await page.waitForTimeout(200);
  }
}
async function whole(page: Page, name: string) {
  await look(page, name);
  expect(await overlaps(page), name).toEqual([]);
}

/** The middle of the other world in the sky, where the map has drawn it. */
async function ball(page: Page): Promise<[number, number]> {
  await expect(page.locator('#next-world')).toBeVisible();
  const r = (await page.locator('#next-world').boundingBox())!;
  return [r.x + r.width / 2, r.y + r.height / 2];
}
/** On the map of the other world, with the flight over. */
async function landed(page: Page, moon: boolean) {
  await expect(page.locator('#mode-command')).toHaveCount(moon ? 0 : 1);
  await expect(page.locator('#mode-route')).toHaveCount(moon ? 0 : 1);
  await expect(page.locator('.stage')).not.toHaveAttribute('data-going');
  expect(page.url().includes('body=moon')).toBe(moon);
}

for (const size of [WIDE, PHONE])
  test(`a press on the Moon flies there, a press on the Earth flies back: ${size[0]}`, async ({ page }) => {
    // Of a country the globe fills the window: the ball is beside a globe that is seen whole.
    await open(page, `at=48,67,${size === PHONE ? 0.6 : 2}`, new FakePlanet(), size);
    await expect(page.getByRole('button', { name: /^(Земля|Луна)$/ })).toHaveCount(0);
    const at = await ball(page);
    await expect(page.locator('.next__name')).toHaveText('Луна');
    await expect(page.locator('.next__hint')).toContainText('Размер и расстояние условные, фаза настоящая.');
    await whole(page, `sky-of-the-earth-${size[0]}`);
    const map = await page.locator('#map').elementHandle();
    await page.mouse.click(...at);
    await landed(page, true);
    // The page is the same: the map, the islands and the account have not been made anew.
    expect(await map!.evaluate((e) => e.isConnected)).toBe(true);
    await expect(page.locator('.next__name')).toHaveText('Земля');
    // Who has flown once is told no more.
    await expect(page.locator('.next__hint')).toHaveCount(0);
    await whole(page, `sky-of-the-moon-${size[0]}`);
    await page.mouse.click(...(await ball(page)));
    await landed(page, false);
  });

test('each world is found where it was left, "back" flies too, a sheet waits', async ({ page }) => {
  await open(page, 'at=43.238,76.945,2&p=layers');
  await ball(page);
  await page.locator('#next-world').focus();
  await page.keyboard.press('Enter');
  await landed(page, true);
  await expect(sheet(page)).toHaveCount(0);
  await page.locator('#mode-weather').click();
  await page.locator('#next-world').focus();
  await page.keyboard.press('Enter');
  await landed(page, false);
  await expect(page).toHaveURL(/at=43\.2\d*,76\.9/);
  await expect(page.locator('#mode-layers')).toHaveAttribute('aria-expanded', 'true');
  await page.goBack();
  await landed(page, true);
  await expect(page.locator('#mode-weather')).toHaveAttribute('aria-expanded', 'true');
  await page.goForward();
  await landed(page, false);
});

test('one search for both worlds', async ({ page }) => {
  await open(page, 'at=43.238,76.945,14');
  await expect(page.locator('#map canvas').first()).toBeVisible();
  const field = page.locator('#search-input');
  // Close to the ground there is no ball: the search takes there.
  await expect(page.locator('#next-world')).toBeHidden();
  await field.fill('тихо');
  const rows = sheet(page).getByRole('option');
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).not.toContainText('Луна');
  await expect(rows.nth(1)).toContainText('Луна, Кратер');
  await look(page, 'search-both');
  await rows.nth(1).click();
  await landed(page, true);
  await expect(sheet(page).getByRole('heading', { name: 'Тихо' })).toBeVisible();
  await expect(page).toHaveURL(/at=-43\.\d+,-1\d\.\d+,[67]/);
  await field.fill('земля');
  await expect(rows.first()).toContainText('Перелететь к Земле');
  await page.keyboard.press('Enter');
  await landed(page, false);
  await field.fill('луна');
  await rows.first().click();
  await landed(page, true);
});

test('without the dataset there is no ball and the Earth is as it was', async ({ page }) => {
  const fake = new FakePlanet();
  fake.installed = false;
  await open(page, '', fake);
  await expect(page.locator('#mode-route')).toBeVisible();
  await expect(page.locator('.veil')).toHaveCount(0);
  await expect(page.locator('.next')).toHaveCount(0);
  await page.locator('#search-input').fill('луна');
  await expect(sheet(page).getByText('Перелететь к Луне')).toHaveCount(0);
  expect(fake.asked('/planets/')).toEqual([]);
});

test('without the dataset it says how to put it in', async ({ page }) => {
  const fake = new FakePlanet();
  fake.installed = false;
  for (const size of [WIDE, PHONE]) {
    await open(page, 'body=moon', fake, size);
    await expect(page.getByText('Карта не установлена: Луна', { exact: true })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Открыть обновления' })).toBeVisible();
    await look(page, 'moon-missing');
  }
  fake.role = null;
  await page.reload();
  await expect(page.getByText('Устанавливать пакеты может администратор сервера.')).toBeVisible();
  await page.getByRole('button', { name: 'К карте Земли' }).click();
  await expect(page).not.toHaveURL(/body=/);
});

test('a server that fails is told about and asked again', async ({ page }) => {
  const fake = new FakePlanet();
  fake.broken = { '/planets/moon': 500 };
  await page.setViewportSize({ width: 1920, height: 1080 });
  await fake.install(page);
  await page.goto('/#body=moon');
  const again = page.getByRole('button', { name: 'Повторить' });
  await expect(again).toBeVisible();
  fake.broken = {};
  await again.click();
  await ready(page);
});

test('names and coordinates are found', async ({ page }) => {
  await open(page);
  const field = page.locator('#search-input');
  await field.fill('тихо');
  await sheet(page).getByText('Тихо', { exact: true }).click();
  await expect(sheet(page).getByRole('heading', { name: 'Тихо' })).toBeVisible();
  await expect(page).toHaveURL(/iau-6163/);
  // The map has come so close that the crater fills a part of the window, whatever the zoom was.
  await expect(page).toHaveURL(/at=-43\.\d+,-1\d\.\d+,[67]/);
  for (const [q, answer] of [['20.19 N 30.77 E', /20,19\d*°\s*с\.\sш\..*30,77\d*°\s*в\.\sд\./], ['43°18′ ю. ш. 11°12′ з. д.', /43,3\d*°\s*ю\.\sш\..*11,2\d*°\s*з\.\sд\./], ['-43.3 -11.2', /43,3\d*°\s*ю\.\sш\..*11,2\d*°\s*з\.\sд\./]] as const) {
    await field.fill(q);
    await expect(sheet(page).getByText(answer).first()).toBeVisible();
  }
  await field.fill('нетакого');
  await expect(sheet(page).getByText('Проверьте написание', { exact: false })).toBeVisible();
});

test('layers: one base, several over it, each with its source and caveat', async ({ page }) => {
  const tiles: string[] = [];
  page.on('request', (r) => void (r.url().includes('/layers/') && tiles.push(r.url())));
  await open(page, 'body=moon&p=layers');
  await expect(sheet(page).getByRole('radio', { name: /WAC/ })).toBeChecked();
  await sheet(page).getByRole('radio', { name: /Kaguya/ }).click();
  await sheet(page).getByRole('switch', { name: /Наибольшая температура/ }).click();
  await sheet(page).getByRole('switch', { name: /Гравитационная/ }).click();
  await expect(page).toHaveURL(/pl=[^&]*kaguya/);
  await expect(page).toHaveURL(/pl=[^&]*diviner-max/);
  await sheet(page).getByRole('button', { name: 'Подробнее: Наибольшая температура' }).click();
  await expect(sheet(page).getByText('а не температура сейчас', { exact: false })).toBeVisible();
  await expect(sheet(page).getByText('DIVINER-MAX test product', { exact: false })).toBeVisible();
  // The engine asks for the pictures of every layer that is on.
  for (const id of ['wac', 'kaguya', 'diviner-max', 'grail']) await expect.poll(() => tiles.some((u) => u.includes(`/api/v1/planets/moon/layers/${id}/main/`)), id).toBe(true);
  await whole(page, 'moon-layers');
  // The value under the mouse.
  await page.mouse.move(1200, 600);
  await page.mouse.move(1204, 604);
  await expect(page.locator('.jm-tip', { hasText: '387' })).toBeVisible();
});

test('a place: coordinates, height, the layers and the sky', async ({ page }) => {
  const fake = await open(page);
  await page.locator('#map canvas').click({ position: { x: 960, y: 540 } });
  await expect(sheet(page)).toContainText('Высота');
  await expect(sheet(page)).toContainText('Местное солнечное время');
  await expect(sheet(page)).toContainText('Земля на небе');
  expect(fake.asked('/elevation').length).toBeGreaterThan(0);
  await whole(page, 'moon-here');
});

test('beyond the tables no position is made up', async ({ page }) => {
  await open(page, 'body=moon&p=weather&t=2060-01-01T00:00Z');
  await expect(sheet(page).getByText('положения Солнца и Земли на этот момент нет', { exact: false })).toBeVisible();
  await expect(sheet(page).getByText('Местное солнечное время')).toHaveCount(0);
});

test('time: the date, the phase, playing and even light', async ({ page }) => {
  await withCalls(page);
  await open(page, 'body=moon&p=time');
  await whole(page, 'moon-time');
  const lit = async () => (await calls(page, 'setSunVector')) as [Json | null][];
  expect((await lit()).at(-1)![0]).toMatchObject({ subsolar: expect.any(Array), earth: expect.any(Array), time: expect.any(String) });
  const before = (await lit()).length;
  await sheet(page).getByRole('button', { name: 'Проиграть' }).click();
  await expect.poll(async () => (await lit()).length).toBeGreaterThan(before + 2);
  await sheet(page).getByRole('button', { name: 'Остановить' }).click();
  await sheet(page).getByRole('switch', { name: /Свет Солнца/ }).click();
  await expect.poll(async () => (await lit()).at(-1)![0]).toBeNull();
  // The date chosen before is still there.
  await expect(page).toHaveURL(/&t=.*&light=off/);
  await sheet(page).getByRole('switch', { name: /Свет Солнца/ }).click();
  await expect(page).toHaveURL(/&t=(?!.*light)/);
});

test('the Earth is looked at from where it is in the frame', async ({ page }) => {
  await withCalls(page);
  // Under the Earth it is overhead; on the far side it is below the ground.
  await open(page, 'body=moon&p=here&here=0,30');
  const button = sheet(page).getByRole('button', { name: 'Посмотреть на Землю' });
  await expect(sheet(page)).toContainText('в кадр не попадает');
  await look(page, 'moon-earth-high');
  await button.click();
  await expect.poll(() => Number(new URL(page.url().replace('#', '?')).searchParams.get('at')?.split(',')[1])).toBeGreaterThan(70);
  await page.goto('/#body=moon&p=here&here=0,170');
  await expect(button).toBeDisabled();
  await expect(sheet(page)).toContainText('Земля здесь под горизонтом');
});

test('measuring: a line, an area, a profile with its relief, a crater', async ({ page }) => {
  const fake = await open(page, 'body=moon&p=measure');
  const map = page.locator('#map canvas');
  const press = (x: number, y: number) => map.click({ position: { x, y } });
  await press(900, 450);
  await press(1100, 500);
  await expect(sheet(page)).toContainText('303');
  await whole(page, 'moon-line');
  await sheet(page).getByText('Площадь', { exact: true }).click();
  await press(1000, 700);
  await expect(sheet(page)).toContainText('Периметр');
  await sheet(page).getByText('Профиль', { exact: true }).click();
  await expect(sheet(page).getByRole('heading', { name: 'Рельеф вдоль линии' })).toBeVisible();
  await expect(page.locator('.strip canvas')).toBeVisible();
  await whole(page, 'moon-profile');
  await page.locator('.strip').scrollIntoViewIfNeeded();
  await page.locator('.strip').press('ArrowRight');
  await expect(page.locator('.strip')).toHaveAttribute('aria-valuenow', '-18');
  await look(page, 'moon-relief');
  await sheet(page).getByText('Кратер', { exact: true }).click();
  await expect(sheet(page)).toContainText('глубина от вала до дна');
  await expect(sheet(page)).toContainText('медиана высот по кругу');
  await whole(page, 'moon-crater');
  expect(fake.asked('"kind":"crater"').length).toBeGreaterThan(0);
});

test('a card tells what is known, whose it is and what is not known', async ({ page }) => {
  await open(page, 'body=moon&p=object&po=iau-6163');
  const card = sheet(page);
  await expect(card).toContainText('85');
  await expect(card).toContainText('По каталогу');
  await expect(card).toContainText('Рассчитано');
  await expect(card.locator('.fact', { hasText: 'Железо (FeO)' })).toContainText(/3,6\sмас\. %.*Среднее по кругу кратера.*45\sкм/);
  await expect(card.locator('.fact', { hasText: 'Титан (Ti)' })).toContainText('нет данных');
  await expect(card.locator('.fact', { hasText: 'Геология' })).toContainText('нет данных');
  await expect(card.getByRole('img', { name: 'Центральная горка кратера Тихо' })).toBeVisible();
  // The engine has no flight over the ground yet: no dead button for it.
  await expect(card.getByRole('button', { name: 'Полёт над поверхностью' })).toHaveCount(0);
  await expect(card.getByRole('button', { name: 'Перелёт' })).toBeVisible();
  await whole(page, 'moon-card');
  // Opened by a link on a phone: its place is not left under the sheet.
  await page.setViewportSize({ width: PHONE[0], height: PHONE[1] });
  await page.reload();
  await ready(page);
  await expect.poll(async () => {
    const [pin, top] = [await page.locator('.pin').first().boundingBox(), await sheet(page).boundingBox()];
    return !!pin && !!top && pin.y > 0 && pin.y + pin.height <= top.y;
  }).toBe(true);
  await page.setViewportSize({ width: WIDE[0], height: WIDE[1] });
  await card.getByRole('button', { name: 'Surveyor 7' }).click();
  await expect(card.getByText('Успешная посадка')).toBeVisible();
});

test('a landing found on the map is told of by its mission', async ({ page }) => {
  await open(page, 'body=moon&p=object&po=o5');
  const card = sheet(page);
  await expect(card.locator('.sheet__head, header').first()).toContainText('Орбитальный аппарат. Намеренное падение');
  await expect(card).toContainText('ESA');
  await expect(card.locator('.fact', { hasText: 'Высота рельефа' })).toContainText(/\d\sм/);
  await expect(card).not.toContainText('Титан');
  await expect(card).not.toContainText('Место посадки');
  await whole(page, 'moon-landing');
  await card.getByRole('button', { name: 'Показать среди миссий' }).click();
  await expect(sheet(page).getByRole('button', { name: /SMART-1/ })).toHaveAttribute('aria-expanded', 'true');
});

test('missions: landings, tracks, orbits with their term', async ({ page }) => {
  await open(page, 'body=moon&p=missions');
  await expect(sheet(page)).toContainText('4 места');
  await sheet(page).getByRole('button', { name: 'Список: Аппараты на орбите' }).click();
  await expect(sheet(page)).toContainText('таблицы действуют');
  await sheet(page).getByRole('switch', { name: /LRO/ }).click();
  await expect(page).toHaveURL(/pl=[^&]*orbit-/);
  await expect(sheet(page)).toContainText('положение предсказано, а не измерено');
  await sheet(page).getByRole('button', { name: 'Список: Посадки и падения' }).click();
  await sheet(page).getByRole('button', { name: /Аппарат без даты/ }).click();
  await expect(sheet(page)).toContainText('нет данных');
  await sheet(page).getByRole('button', { name: /Луна-5/ }).click();
  await expect(sheet(page)).toContainText('надёжного места нет');
  await sheet(page).getByRole('button', { name: 'Список: Пройденные пути' }).click();
  await sheet(page).getByRole('button', { name: /Луноход-2/ }).click();
  await expect(sheet(page)).toContainText('Открытых данных пути с правом использования не найдено');
  await sheet(page).getByRole('button', { name: /Apollo 17.*Путь ровера/ }).click();
  await expect(sheet(page)).toContainText('по ортомозаике');
  await whole(page, 'moon-missions');
});

test('a landing opens from its point on the map and from the keyboard', async ({ page }) => {
  // Its point is in the middle of the map.
  await open(page, 'body=moon&at=20.19,30.77,4&p=missions');
  const entry = (name: RegExp) => sheet(page).getByRole('button', { name });
  const site = entry(/^Apollo 17(?!.*Путь ровера)/);
  await expect(site).toHaveAttribute('aria-expanded', 'false');
  await expect(async () => {
    await page.mouse.click(WIDE[0] / 2, WIDE[1] / 2);
    await expect(site).toHaveAttribute('aria-expanded', 'true', { timeout: 500 });
  }).toPass();
  await expect(sheet(page).getByRole('heading', { name: 'Миссии' })).toBeVisible();
  const other = entry(/Surveyor 7/);
  await other.focus();
  await page.keyboard.press('Enter');
  await expect(other).toHaveAttribute('aria-expanded', 'true');
  await expect(site).toHaveAttribute('aria-expanded', 'false');
});

test('sides and poles, the plane, flights when the engine can', async ({ page }) => {
  await withCalls(page);
  await open(page, 'body=moon&p=view');
  await sheet(page).getByRole('button', { name: 'Южный полюс' }).click();
  await expect(page).toHaveURL(/at=[^&]*-(8\d|90)/);
  await sheet(page).getByRole('button', { name: 'Обратная сторона' }).click();
  await expect(page).toHaveURL(/at=[^&]*180/);
  await sheet(page).getByRole('button', { name: 'Полёт над поверхностью' }).click();
  const [[path]] = (await calls(page, 'flight')) as [[{ position: number[]; altitude: number }[]]];
  expect(path.length).toBeGreaterThan(10);
  expect(path.every((p) => p.position.every(Number.isFinite) && p.altitude > 0)).toBe(true);
  await sheet(page).getByText('Плоская карта', { exact: true }).click();
  await expect(page).toHaveURL(/flat=1/);
  await whole(page, 'moon-view');
});

for (const lang of ['ru', 'kk', 'en'] as const)
  test(`nothing lies on anything: ${lang}`, async ({ page }) => {
    test.setTimeout(420_000);
    await page.addInitScript((l) => localStorage.setItem('jm.settings', JSON.stringify({ language: l })), lang);
    await open(page, 'body=moon&pl=wac,diviner-max:80,geology:60');
    for (const [w, h] of [WIDE, [1280, 800], [780, 1024], PHONE] as const) {
      await page.setViewportSize({ width: w, height: h });
      for (const panel of ['', 'view', 'layers', 'missions', 'places', 'weather', 'analytics', 'measure', 'about', 'object&po=iau-6163']) {
        await page.goto(`/#body=moon&pl=wac,diviner-max:80,geology:60${panel && `&p=${panel}`}`);
        await expect(sheet(page)).toHaveCount(panel ? 1 : 0);
        if (lang === 'ru' && (w === 1920 || w === 390)) await whole(page, `moon-all-${panel.split('&')[0] || 'map'}`);
        else {
          await still(page);
          expect(await overlaps(page), `${w} ${panel}`).toEqual([]);
        }
      }
    }
  });

test('the Earth keeps its tools in place', async ({ page }) => {
  for (const lang of ['ru', 'kk', 'en'] as const) {
    await page.addInitScript((l) => localStorage.setItem('jm.settings', JSON.stringify({ language: l })), lang);
    await open(page, '', new FakePlanet(), WIDE);
    await page.reload();
    for (const [w, h] of [WIDE, [1480, 900], [1440, 900], [1260, 800], [1024, 768], [820, 1180], [780, 1024], [720, 1024], PHONE] as const) {
      await page.setViewportSize({ width: w, height: h });
      await still(page);
      await expect.poll(() => overlaps(page), `${lang} ${w}`).toEqual([]);
      if (process.env.SHOTS && lang === 'ru') await page.screenshot({ path: `${process.env.SHOTS}/earth-${w}.png` });
    }
  }
});

test('a light theme', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await open(page, 'body=moon&pl=wac,diviner-max:80&p=layers');
  await whole(page, 'moon-light');
});
