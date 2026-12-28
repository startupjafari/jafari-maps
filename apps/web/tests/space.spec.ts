/* Launches of rockets and the aurora: every launch of a pad can be reached, no time is shown more exactly than it is known, and the
 * oval says that it is a forecast. The answers are made here. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers, modelLayer } from './fake-layers';
import { look, SIZES, THEMES } from './look';

const names = (ru: string) => ({ ru, kk: ru, en: ru });
const HOUR = 3_600_000;
const iso = (ms: number) => new Date(ms).toISOString();
const sheet = (p: Page) => p.locator('#sheet');
const plate = (p: Page) => p.getByRole('region', { name: 'Полярные сияния', exact: true });
const PAD = [68.4, 46.9] as const;
const source = { id: 'launch-library', name: 'Launch Library', names: names('Запуски ракет'), license: 'LicenseRef-TheSpaceDevs', attribution: 'The Space Devs, Launch Library 2', url: 'https://example.org/' };
const KINDS = [['go', 'Готов к старту', '#2f9e44'], ['unsure', 'Дата под вопросом', '#868e96'], ['success', 'Успешно', '#0c8599']] as const;

async function open(page: Page, hash: string, storms: [number, object] | null = null) {
  const fake = new FakeLayers();
  const kinds = KINDS.map(([id, n, color]) => ({ id, names: names(n), count: 1, color }));
  fake.layers.push(
    { ...fake.layers[8], id: 'launch-library', names: names('Запуски ракет'), icon: 'rocket', theme: 'space', source, categories: kinds, legend: [] },
    modelLayer('oval', 'Полярные сияния', false, {
      id: 'noaa-aurora', theme: 'space', icon: 'sparkles',
      raster: { version: 5, min_zoom: 0, max_zoom: 4, bbox: [-180, -90, 180, 90], layer: 'oval', field: 'probability', now: true, times: [{ at: iso(Date.now() + HOUR / 2), since: null }] },
      legend: ['2…10 %', '10…30 %', '≥ 30 %'].map((n, i) => ({ color: ['#1fd18a', '#22e08a', '#7df04a'][i], names: names(n) })),
    }),
  );
  await fake.install(page);
  const all: Record<string, [string, string, number, string]> = {
    soon: ['Союз 2.1б | Прогресс МС-34', 'go', Date.now() + 26 * HOUR, 'second'],
    later: ['Союз 2.1а | Союз МС-30', 'unsure', Date.UTC(2031, 0, 31), 'month'],
    past: ['Протон-М | Экспресс', 'success', Date.UTC(2026, 11, 20, 10), 'second'],
  };
  const plan = (id: string) => ({ at: iso(all[id]![2]), precision: all[id]![3], over: all[id]![1] === 'success' });
  await page.route(/\/api\/v1\/catalog\/objects\?/, (r) => {
    const marks = new URL(r.request().url()).searchParams.get('layers')!.includes('launch-library') ? [{ at: PAD, n: 3, id: 'soon', by: { go: 1, unsure: 1, success: 1 } }] : [];
    return r.fulfill({ json: { layers: { 'launch-library': { total: marks.length * 3, truncated: false, marks, shapes: [] } } } });
  });
  await page.route(/\/api\/v1\/sources\/launch-library\/objects\/[^/?]+\?/, (r) => {
    const id = new URL(r.request().url()).pathname.split('/').at(-1)!;
    const [name, category] = all[id]!;
    return r.fulfill({ json: {
      id, layer: 'launch-library', names: { en: name }, category: { id: category, names: kinds.find((k) => k.id === category)!.names }, position: PAD, bbox: null, observed: iso(Date.now() - HOUR), until: null,
      props: [{ id: 'purpose', names: names('Назначение'), unit: null, value: 'Resupply' }, { id: 'pad', names: names('Площадка'), unit: null, value: '31/6' }],
      source, time: { kind: 'observation', observed: iso(Date.now() - HOUR), fetched: iso(Date.now() - HOUR), fresh_for: 43200 }, status: 'current', snapshot: false, page: null, also: [],
      planned: plan(id), beside: Object.keys(all).filter((x) => x !== id).map((x) => ({ id: x, names: { en: all[x]![0] }, category: all[x]![1], planned: plan(x) })),
    } });
  });
  const [status, json] = storms ?? [200, {
    fetched: iso(Date.now()), source, now: { from: iso(Date.now() - HOUR), kp: 2.33, field: 'calm', storm: null },
    ahead: [{ from: iso(Date.now() + 24 * HOUR), kp: 5.67, field: 'storm', storm: 2 }],
  }];
  await page.route(/\/api\/v1\/live\/storms$/, (r) => r.fulfill({ status, json }));
  await page.goto(hash);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  return fake;
}

test('a press on a pad opens the next launch, and the others are a press away', async ({ page }) => {
  await open(page, '/#at=46.9,68.4,5&l=launch-library');
  const box = (await page.locator('#map').boundingBox())!;
  await expect(async () => {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await expect(sheet(page)).toContainText('Прогресс МС-34', { timeout: 1500 });
  }).toPass({ timeout: 45_000 });
  await expect(sheet(page)).toContainText('Доставка грузов на станцию');
  await expect(sheet(page)).toContainText('Готов к старту');
  const timer = sheet(page).getByRole('timer');
  await expect(timer).toHaveText(/^1\sдень 0[12]:\d\d:\d\d$/);
  const before = await timer.textContent();
  await expect(timer).not.toHaveText(before!);

  await sheet(page).getByRole('button', { name: /Союз МС-30/ }).click();
  await expect(sheet(page)).toContainText('январь 2031');
  await expect(sheet(page)).toContainText('день неизвестен');
  await expect(sheet(page).getByRole('timer')).toHaveCount(0);
  await sheet(page).getByRole('button', { name: /Экспресс/ }).click();
  await expect(sheet(page)).toContainText('Старт был');
  await expect(sheet(page).getByRole('timer')).toHaveCount(0);
});

test('the oval is a forecast with a key and the magnetic field in a word', async ({ page }) => {
  const fake = await open(page, '/#at=65,20,2&l=noaa-aurora');
  await expect(plate(page)).toContainText('не наблюдение');
  await expect(plate(page)).toContainText('спокойно');
  await expect(plate(page)).toContainText(/буря G2/);
  await expect.poll(() => fake.times.map((p) => p.get('layer'))).toContain('oval');
  // It is not the weather: no times to choose.
  await expect(page.getByRole('region', { name: 'Время прогноза' })).toBeHidden();
  await plate(page).getByRole('button', { name: 'Убрать полярные сияния' }).click();
  await expect(plate(page)).toBeHidden();
  await expect(page).not.toHaveURL(/noaa-aurora/);
});

test('without the magnetic field the oval is still there and nothing is made up', async ({ page }) => {
  await open(page, '/#at=65,20,2&l=noaa-aurora', [409, { error: { code: 'disabled', message: 'x' } }]);
  await expect(plate(page)).toContainText('не наблюдение');
  await expect(plate(page)).not.toContainText('Магнитное поле');
});

for (const theme of THEMES)
  test(`the card and the plate are readable, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
    await open(page, '/#at=60,68.4,3&l=noaa-aurora,launch-library&p=thing&so=launch-library/soon');
    for (const [width, height] of SIZES) {
      await page.setViewportSize({ width, height });
      await look(page, 'space');
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto('/#at=65,20,2&l=noaa-aurora');
    await expect(plate(page)).toContainText('не наблюдение');
    await look(page, 'space-plate');
  });
