/* Regions of any country: the numbers here are round and made up for the test. */
import { expect, type Page, test } from '@playwright/test';
import { FakeLayers } from './fake-layers';

const names = (ru: string) => ({ ru, kk: ru, en: ru });
const sheet = (p: Page) => p.locator('#sheet');
const layer = (id: string, territories: string, title: string) => ({
  id, group: 'other', names: names(title), origin: 'source', geometry: 'area', statistics: true, territories, color: '#5f3dc4', icon: 'chart-column', min_zoom: 0, count: 12, version: '1', classes: [], categories: [],
  source: { id, name: title, names: names(title), license: 'CC-BY-4.0', attribution: title, url: 'https://example.org/terms' },
  time: { kind: 'reference', observed: null, fetched: '2026-12-24T00:00:00Z', fresh_for: 3888000 }, status: 'current', raster: null, legend: [],
});
const unit = (code: string, level: string, name: string, people: number, parent: string | null) => ({ code, level, parent, names: names(name), at: [10, 51], object: null, area: 100, values: { population: [people] } });
const answer = (units: unknown[]) => ({
  source: { id: 'x', fetched: '2026-12-24T00:00:00Z' }, map: null, units,
  indicators: [{ id: 'population', names: names('Население, оценка'), unit: 'people', decimals: 0, period: 'end', about: {}, page: null, total: true, derived: null, years: [2026], levels: ['country', 'region'] }],
});
const WORLD = answer([unit('WLD', 'world', 'Весь мир', 9000, null), unit('DEU', 'country', 'Германия', 80, 'WLD')]);
const LANDS = answer([unit('DE', 'country', 'Германия', 80, null), unit('FR', 'country', 'Франция', 60, null)]);
const OF: Record<string, unknown> = {
  DE: answer([unit('DE', 'country', 'Германия', 80, null), unit('DE-BY', 'region', 'Бавария', 13, 'DE'), unit('DE-BE', 'region', 'Берлин', 4, 'DE')]),
  FR: answer([unit('FR', 'country', 'Франция', 60, null), unit('FR-IDF', 'region', 'Иль-де-Франс', 12, 'FR'), unit('FR-BRE', 'region', 'Бретань', 3, 'FR')]),
};

test('regions of a country are chosen, listed and compared with it', async ({ page }) => {
  await new FakeLayers().install(page);
  const layers = [layer('world', 'countries', 'Страны'), layer('regions', 'regions', 'Области')];
  await page.route('**/api/v1/catalog?*', (r) => r.fulfill({ json: { groups: [{ id: 'other', names: names('Другое') }], layers, preparing: false } }));
  await page.route('**/api/v1/statistics/**', (r) => {
    const url = new URL(r.request().url());
    if (url.pathname.endsWith('/borders')) return r.fulfill({ json: { type: 'FeatureCollection', features: [] } });
    const land = url.searchParams.get('country');
    return r.fulfill({ json: url.pathname.includes('/world') ? WORLD : land ? OF[land] : LANDS });
  });
  await page.goto('/#at=51,10,5&p=stats&l=regions:in_de');
  await expect(sheet(page).getByRole('button', { name: /Бавария/ })).toBeVisible({ timeout: 90_000 });
  await expect(sheet(page)).toContainText('По стране: 80');
  await expect(sheet(page).getByRole('radio', { name: 'Области стран' })).toBeChecked();
  await expect(sheet(page)).toContainText('Статистика областей');

  await sheet(page).getByRole('combobox', { name: 'Страна' }).click();
  await page.getByRole('option', { name: 'Франция' }).click();
  await expect(sheet(page).getByRole('button', { name: /Иль-де-Франс/ })).toBeVisible();
  expect(page.url()).toContain('in_fr');

  await sheet(page).getByRole('button', { name: /Иль-де-Франс/ }).click();
  await expect(sheet(page)).toContainText('20 % от страны'.replace(' %', '\u00a0%'));
  await expect(sheet(page)).toContainText('FR-IDF');
});
