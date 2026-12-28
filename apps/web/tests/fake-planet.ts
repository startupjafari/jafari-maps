/* A server with a small made-up body under the id of the Moon: every request is answered here, so no real server is needed. The
 * numbers are invented for the tests and exist only in them. */
import type { Page, Route } from '@playwright/test';

export type Json = Record<string, unknown>;
const three = (ru: string, kk = ru, en = ru) => ({ kk, ru, en });
const RADIUS = 1_737_400;
const DAY = 86_400_000;
const source = (id: string, more: Json = {}) => ({ id, product: `${id.toUpperCase()} test product`, url: 'https://example.org/data', citation: 'Test citation, 2020', license: 'LicenseRef-NASA-Open', attribution: 'NASA/GSFC/Arizona State University', ...more });
const every = { main: { min_zoom: 0, max_zoom: 6 }, north: { min_zoom: 0, max_zoom: 5 }, south: { min_zoom: 0, max_zoom: 5 } };
const layer = (id: string, group: string, ru: string, more: Json = {}) => ({
  id, group, names: three(ru), description: three(`${ru}: что показывает слой и как его читать.`), frames: every, coverage: 'global', default_opacity: 0.8, base: false, legend: null, values: null, resolution_m: 400,
  acquired: ['2009-07-05', '2016-09-15'], published: '2017-01-01', source: source(id), processing: three('Приведено к средним координатам Луны и нарезано на плитки.'), caveat: null, ...more,
});
export const LAYERS = [
  layer('wac', 'imagery', 'Снимок LROC WAC', { base: true, resolution_m: 100 }),
  layer('kaguya', 'imagery', 'Снимок Kaguya TC', { base: true, resolution_m: 60 }),
  layer('color-relief', 'relief', 'Высоты цветом', { legend: { kind: 'ramp', unit: 'm', stops: [[-8000, '#2b3f8f'], [0, '#6fae7a'], [8000, '#f3efe6']] }, values: { scale: 1, offset: 0, unit: 'm', decimals: 0 } }),
  layer('diviner-max', 'temperature', 'Наибольшая температура', { legend: { kind: 'ramp', unit: 'K', stops: [[25, '#1b1464'], [200, '#b5179e'], [400, '#ffd166']] }, values: { scale: 0.1, offset: 0, unit: 'K', decimals: 0 }, caveat: three('Это наибольшая температура за время наблюдений, а не температура сейчас.') }),
  layer('ice-m3', 'ice', 'Признаки льда на поверхности', { coverage: 'poles>70', legend: { kind: 'classes', items: [{ color: '#4cc9f0', names: three('Признак есть') }] }, caveat: three('Признак в отражённом свете, а не измеренное количество льда.') }),
  layer('geology', 'geology', 'Геологическая карта', { legend: { kind: 'classes', items: Array.from({ length: 14 }, (_, i) => ({ color: `hsl(${i * 25} 60% 55%)`, names: three(`Породы, возраст ${i + 1}`), code: `U${i}` })) } }),
  layer('grail', 'gravity', 'Гравитационная аномалия', { legend: { kind: 'ramp', unit: 'mGal', stops: [[-600, '#2166ac'], [0, '#f7f7f7'], [600, '#b2182b']] }, values: { scale: 0.1, offset: 0, unit: 'mGal', decimals: 0 } }),
  layer('sunlight', 'light', 'Доля времени на свету', { legend: { kind: 'ramp', unit: '%', stops: [[0, '#0b132b'], [100, '#ffe066']] }, values: { scale: 0.5, offset: 0, unit: '%', decimals: 0 } }),
];
const VALUES: Record<string, number | null> = { 'color-relief': -1240, 'diviner-max': 387.4, grail: -212, sunlight: 46 };
const fact = (value: unknown, unit: string | null, confidence: string, from = 'iau') => ({ value, unit, confidence, source: source(from) });
const CRATER = {
  id: 'iau-6163', class: 'crater', name: 'Tycho', names: { en: 'Tycho', ru: 'Тихо', kk: 'Тихо' }, position: [-11.36, -43.31], diameter_m: fact(85_290, 'm', 'catalogue'), depth_m: fact(4700, 'm', 'derived', 'lola'),
  iron_feo: { ...fact(3.6, 'wt%', 'derived', 'lunar-prospector'), over: 'disc', resolution_m: 15_161, footprint_m: 45_000 },
  origin: fact(three('Тихо Браге, датский астроном'), null, 'catalogue'), approved: fact('1935', null, 'catalogue'), missions: [{ id: 'surveyor-7', names: three('Surveyor 7') }],
  photos: [{ file: 'tycho.png', caption: three('Центральная горка кратера Тихо'), credit: 'NASA/GSFC/Arizona State University', license: 'LicenseRef-NASA-Open', source: source('lroc') }],
};
/** One pixel: the picture itself is not judged. */
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64');

/** Round the poles in 118 minutes, 92 km high; a row every ten. */
function circle(n: number) {
  const a = Array.from({ length: n }, (_, i) => (i * 2 * Math.PI) / 11.8);
  const km = RADIUS / 1000 + 92;
  return { x_km: a.map((v) => km * Math.cos(v)), y_km: a.map(() => 0), z_km: a.map((v) => km * Math.sin(v)) };
}
/** Even steps for a month around now. */
function ephemeris(now: number) {
  const step = 6 * 3600;
  const start = Math.floor((now - 20 * DAY) / 1000);
  const at = Array.from({ length: 200 }, (_, i) => (i * step) / 86_400 - 20);
  const wrap = (v: number) => ((((v + 180) % 360) + 360) % 360) - 180;
  return {
    version: 1, body: 'moon', from: new Date((start + step) * 1000).toISOString(), to: new Date((start + 198 * step) * 1000).toISOString(), start, step_s: step, count: 200,
    columns: { sun_lon: at.map((d) => wrap(-60 - d * 12.19)), sun_lat: at.map(() => 1.2), sun_km: at.map(() => 149_000_000), earth_lon: at.map((d) => 5 * Math.sin(d / 4)), earth_lat: at.map((d) => 4 * Math.cos(d / 4)), earth_km: at.map(() => 384_400) },
    source: source('naif-de440'),
    orbits: [{ id: 'lro', names: three('LRO'), start, step_s: 600, count: 4000, tracked_until: new Date(now - 3 * DAY).toISOString(), ...circle(4000), source: source('horizons') }],
  };
}

export class FakePlanet {
  installed = true;
  role: string | null = 'owner';
  layers: Json[] = LAYERS;
  /** By a piece of the path: the answer is this code instead. */
  broken: Record<string, number> = {};
  /** What was asked of the server, `METHOD path body`. */
  log: string[] = [];

  async install(page: Page) {
    await page.route('**/api/v1/**', (r) => this.#answer(r));
  }
  asked = (part: string) => this.log.filter((l) => l.includes(part));

  async #answer(r: Route) {
    const req = r.request();
    const url = new URL(req.url());
    const path = url.pathname.replace('/api/v1', '');
    this.log.push(`${req.method()} ${path}${url.search} ${req.postData() ?? ''}`.trim());
    const json = (v: unknown) => r.fulfill({ json: v });
    const no = (status: number, code: string) => r.fulfill({ status, json: { error: { code, message: code } } });
    const bad = Object.keys(this.broken).find((k) => path.includes(k));
    if (bad) return no(this.broken[bad]!, this.broken[bad] === 404 ? 'not_found' : 'internal');
    if (path === '/auth/status') return json({ setup_required: false, public_access: true, version: '1.0.0', mode: 'air-gapped', ldap: false });
    if (path === '/auth/me') return this.role ? json({ user: { id: 'u1', login: 'owner', name: 'Владелец', role: this.role, totp: false, origin: 'local' }, organization: { id: 'o1', name: 'Jafari' } }) : no(401, 'unauthorized');
    if (path === '/datasets')
      return json([
        { id: 'kazakhstan', version: '1', names: three('Казахстан'), bbox: [46, 40, 88, 56], min_zoom: 0, max_zoom: 14, capabilities: ['tiles', 'search'], attribution: [{ text: '© OpenStreetMap contributors', url: 'https://example.org' }], terrain: null },
        ...(this.installed ? [{ id: 'moon', version: '1.0.0', body: 'moon', names: three('Луна', 'Ай', 'Moon'), bbox: [-180, -85, 180, 85], min_zoom: 0, max_zoom: 10, capabilities: ['tiles', 'search'], attribution: [{ text: 'NASA/GSFC/Arizona State University', url: 'https://example.org' }], terrain: { max_zoom: 8, bbox: [-180, -85, 180, 85] } }] : []),
      ]);
    if (path === '/planets/moon') return this.installed ? json({ body: { id: 'moon', radius: RADIUS, crs: 'IAU_2015:30100' }, dataset: 'moon', layers: this.layers, missions: true, ephemeris: (({ from, to }) => ({ from, to }))(ephemeris(Date.now())) }) : no(404, 'not_found');
    if (path === '/planets/moon/ephemeris') return json(ephemeris(Date.now()));
    if (path === '/planets/moon/missions')
      return json({
        version: 1, body: 'moon',
        labels: { kind: { lander: three('Посадочный аппарат'), orbiter: three('Орбитальный аппарат') }, outcome: { landed: three('Успешная посадка'), planned_impact: three('Намеренное падение') }, track: { rover: three('Путь ровера') } },
        sites: [
          { id: 'surveyor-7', names: three('Surveyor 7'), position: [-11.47, -40.98], date: '1968-01-10', operator: 'NASA', kind: 'lander', outcome: 'landed', confidence: 'measured', uncertainty_m: 5, position_source: { id: 'lroc', method: 'NAC' }, facts: [{ id: 'nssdca', url: 'https://example.org/1' }] },
          { id: 'apollo-17', names: three('Apollo 17'), position: [30.77, 20.19], date: '1972-12-11', operator: 'NASA', kind: 'lander', outcome: 'landed', confidence: 'measured', uncertainty_m: null, position_source: { id: 'lroc' }, facts: [], objects: [{ id: 'A17_ALSEP', names: three('Центральная станция ALSEP'), position: [30.76, 20.19] }] },
          { id: 'smart-1', names: three('SMART-1'), position: [-46.2, -34.3], date: '2006-09-03', operator: 'ESA', kind: 'orbiter', outcome: 'planned_impact', confidence: 'catalogue', position_source: { id: 'nssdca' } },
          { id: 'unknown', names: three('Аппарат без даты'), position: [60, 10], position_source: { id: 'nssdca' } },
        ],
        tracks: [{ id: 'apollo-17', mission: 'apollo-17', kind: 'rover', eva: null, lines: [[[30.76, 20.19], [30.6, 20.1], [30.5, 20.12]], [[30.76, 20.19], [30.8, 20.3]]], drawn_length_m: 13_000, confidence: 'measured', uncertainty_m: null, source: 'lroc', method: three('Путь ровера за три выхода по ортомозаике.') }],
        missing_sites: [{ id: 'luna-5', names: three('«Луна-5»'), date: '1965-05-12', reason: three('Источники расходятся примерно на 1000 км, надёжного места нет.') }],
        missing_tracks: [{ id: 'lunokhod-2', names: three('«Луноход-2»'), start: [30.41, 25.99], end: null, reason: three('Открытых данных пути с правом использования не найдено.') }],
        sources: { lroc: source('lroc'), nssdca: source('nssdca') },
      });
    if (path.startsWith('/planets/moon/objects/')) return path.endsWith('/iau-6163') ? json(CRATER) : path.endsWith('/o5') ? json({ id: 'o5', class: 'landing_site', names: { ru: 'SMART-1', local: 'SMART-1' }, position: [-46.2, -34.3], facts: {}, missions: [], photos: [] }) : no(404, 'not_found');
    if (path.startsWith('/planets/moon/photos/')) return r.fulfill({ body: PNG, contentType: 'image/png' });
    if (path === '/planets/moon/values') {
      const b = req.postDataJSON() as { points: unknown[]; layers: string[] };
      return json({ values: Object.fromEntries(b.layers.map((l) => [l, b.points.map(() => VALUES[l] ?? null)])) });
    }
    if (path === '/planets/moon/measure') {
      const { kind } = req.postDataJSON() as { kind: string };
      const n = 60;
      const height = Array.from({ length: n }, (_, i) => Math.round(-1500 + 900 * Math.cos(i / 6) + 300 * Math.sin(i / 2)));
      if (kind === 'line') return json({ length_m: 303_234 });
      if (kind === 'area') return json({ area_m2: 5.4e10, perimeter_m: 940_000 });
      if (kind === 'crater') return json({ diameter_m: 85_000, rim_m: 720, floor_m: -3980, depth_m: 4700, uncertainty_m: 60, method: three('Вал — медиана высот по кругу, дно — медиана у середины.') });
      return json({ length_m: 303_234, profile: { distance: height.map((_, i) => (i * 303_234) / (n - 1)), height, ascent: 4000, descent: 3900, min: Math.min(...height), max: Math.max(...height) } });
    }
    if (path === '/elevation') {
      const { points } = req.postDataJSON() as { points: [number, number][] };
      return json({ heights: points.map(([x, y]) => Math.round(1500 * Math.sin(x * 2.1) * Math.cos(y * 1.7) - 800)) });
    }
    if (path === '/search') {
      const q = (url.searchParams.get('q') ?? '').toLowerCase();
      if (url.searchParams.get('dataset') !== 'moon')
        return json({ hits: 'тихое'.startsWith(q) ? [{ id: 'n77', class: 'village', name: 'Тихое', address: null, position: [70.1, 52.3], bbox: null, distance: null, score: 0.9 }] : [] });
      return json({ hits: ['tycho', 'тихо'].some((n) => n.startsWith(q)) ? [{ id: 'iau-6163', class: 'crater', name: 'Тихо', address: null, position: CRATER.position, bbox: [-13.3, -44.7, -9.4, -41.9], distance: null, score: 1 }] : [] });
    }
    if (/^\/(tiles|terrain|satellite)\//.test(path) || path.includes('/layers/')) return r.fulfill({ status: 204 });
    if (/^\/(places|layers|themes|sources|catalog|assistant\/commands)/.test(path)) return json([]);
    if (path === '/data/status') return json({ mode: 'air-gapped', manageable: true, disk: { total: 5e11, free: 1e11 }, datasets: [], trusted_keys: [] });
    if (path.startsWith('/data/')) return json(path === '/data/updates' ? { configured: false } : []);
    return no(404, 'not_found');
  }
}
