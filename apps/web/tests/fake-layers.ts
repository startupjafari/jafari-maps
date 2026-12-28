/* The catalogue of layers in every state a server can give it. It exists only in tests; the same panel against a real server is
 * the last part of layers.spec.ts. */
import { deflateSync } from 'node:zlib';
import type { Page, Route } from '@playwright/test';

type Json = Record<string, unknown>;
const names = (ru: string, kk = ru, en = ru) => ({ ru, kk, en });
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
const OSM = { id: 'osm', name: 'OpenStreetMap', license: 'ODbL-1.0', attribution: '© OpenStreetMap contributors', url: 'https://www.openstreetmap.org/copyright' };
const source = (id: string, name: string, license = 'CC-BY-4.0') => ({ id, name, license, attribution: name, url: 'https://example.org/licence' });
const reference = { kind: 'reference', observed: '2026-12-21T00:00:00Z', fetched: '2026-12-22T09:00:00Z', fresh_for: 31536000 };
const kinds = (...k: [string, string, number, string?][]) => k.map(([id, ru, count, color]) => ({ id, names: names(ru), count, color: color ?? null }));

const layer = (id: string, group: string, title: string, color: string, icon: string, o: Json = {}) => ({
  id, group, names: names(title), origin: 'map', geometry: 'point', color, icon, min_zoom: 0, count: 100, version: '261221', classes: [], categories: [], source: OSM, time: reference, status: 'local', raster: null, legend: [], ...o,
});
const live = (id: string, title: string, color: string, icon: string, o: Json = {}) =>
  layer(id, 'live', title, color, icon, { origin: 'source', source: source(id, `${title}, служба наблюдений`), time: { kind: 'observation', observed: ago(12), fetched: ago(4), fresh_for: 7200 }, status: 'current', version: '1', ...o });

/** Made anew for every test: the ages are counted from its start. */
const layers = (): Json[] => [
  layer('education', 'services', 'Образование', '#3b82f6', 'graduation-cap', { count: 12480, classes: ['school', 'kindergarten', 'university'], categories: kinds(['school', 'Школы', 7210], ['kindergarten', 'Детские сады', 4100], ['university', 'Университеты', 420], ['college', 'Колледжи', 750]) }),
  layer('health', 'services', 'Здравоохранение', '#ef4444', 'hospital', { count: 5210, classes: ['hospital', 'clinic'], categories: kinds(['hospital', 'Больницы', 1210], ['clinic', 'Поликлиники и клиники', 4000]) }),
  layer('pharmacies', 'services', 'Аптеки', '#16a34a', 'pill', { count: 3904, classes: ['pharmacy'] }),
  layer('food', 'services', 'Рестораны и кафе', '#ea580c', 'utensils', { count: 8011, classes: ['food', 'cafe', 'bar'] }),
  layer('fuel', 'transport', 'АЗС и СТО', '#ca8a04', 'fuel', { count: 6120, classes: ['fuel', 'car_service'] }),
  layer('transit', 'transport', 'Общественный транспорт', '#0891b2', 'bus-front', { count: 21050, min_zoom: 15, classes: ['bus_stop'] }),
  layer('water', 'nature', 'Реки и озёра', '#0ea5e9', 'waves', { geometry: 'area', count: 48213, classes: ['lake', 'river', 'river_area'], categories: kinds(['lake', 'Озёра и пруды', 30112], ['river', 'Реки', 18101]) }),
  layer('forest', 'nature', 'Леса', '#15803d', 'tree-pine', { geometry: 'area', count: 9120, classes: ['forest'] }),
  live('quakes', 'Землетрясения', '#d6336c', 'activity', { count: 3, categories: kinds(['weak', 'Слабые', 2, '#f59e0b'], ['strong', 'Сильные', 1, '#d6336c']), about: names('Автоматические определения, магнитуда может уточняться.') }),
  live('weather', 'Погода в аэропортах', '#1c7ed6', 'cloud-sun', { count: 24, status: 'stale', time: { kind: 'observation', observed: ago(400), fetched: ago(390), fresh_for: 7200 } }),
  live('floods', 'Паводки', '#7048e8', 'waves', { geometry: 'raster', count: null, time: { kind: 'forecast', observed: ago(-180), fetched: ago(50), fresh_for: 86400 }, raster: { version: 3, min_zoom: 3, max_zoom: 6, bbox: [46, 40, 88, 56] }, legend: [{ color: '#ffd43b', names: names('Повышенный риск') }, { color: '#e03131', names: names('Высокий риск') }] }),
  live('air', 'Качество воздуха', '#2f9e44', 'wind', { count: 0, status: 'unavailable', time: { kind: 'observation', observed: ago(3000), fetched: ago(2900), fresh_for: 7200 } }),
  live('cameras', 'Камеры на дорогах', '#495057', 'video', { count: 0, status: 'empty', time: null }),
  live('tolls', 'Камеры платных дорог', '#495057', 'video', { count: 0, status: 'empty', time: null, readiness: 'needs_agreement', reason: names('Нужно письменное согласие оператора.') }),
];
/** A storm with its way and forecast, or an ocean without storms. */
export const stormLayer = (count: number) =>
  live('storms', 'Ураганы и тайфуны', '#7048e8', 'cyclone', {
    theme: 'storms', count, nothing: names('Сейчас ураганов нет', 'Қазір дауыл жоқ', 'No hurricanes now'),
    categories: [...kinds(['h3', 'Ураган (тайфун), категория 3', count, '#e8590c'], ['behind', 'Пройденный путь', count, '#868e96']), { id: 'ahead', names: names('Прогноз пути'), count, color: '#7048e8', dashed: true }, ...kinds(['cone', 'Область прогноза', count, '#7048e8'])],
  });
/** Three days of a model, from six hours ago. A layer with sums has intervals. */
const RUN = Math.floor(Date.now() / 21_600_000) * 21_600_000 - 21_600_000;
const at = (i: number) => new Date(RUN + i * 21_600_000).toISOString();
export const modelLayer = (id: string, title: string, sum = false, o: Json = {}) =>
  live(`model_${id}`, title, '#1971c2', 'cloud-rain', {
    geometry: 'raster', count: null, source: source('model', 'Служба прогнозов'), time: { kind: 'forecast', observed: at(0), fetched: ago(30), issued: at(0), fresh_for: 129600 },
    raster: { version: 7, min_zoom: 0, max_zoom: 7, bbox: [-180, -90, 180, 90], layer: id, field: id === 'rain' ? 'precipitation' : id, times: Array.from({ length: 12 }, (_, i) => ({ at: at(i + 1), since: sum ? at(i) : null })) },
    legend: [{ color: '#c6dbef', names: names('0,2…1 мм', '0,2…1 мм', '0.2…1 mm') }, { color: '#6baed6', names: names('1…5 мм', '1…5 мм', '1…5 mm') }, { color: '#08519c', names: names('≥ 5 мм', '≥ 5 мм', '≥ 5 mm') }], ...o,
  });
/** Pictures by days; a place is not in all of them. */
const DAYS = [{ version: 3, at: '2026-09-10', current: true }, { version: 2, at: '2023-07-04', current: false }, { version: 1, at: '2019-06-25', current: false }];
export const pictureLayer = () =>
  live('days', 'Снимки по датам', '#1971c2', 'satellite', {
    geometry: 'raster', theme: 'satellite', count: null, status: 'local', time: { kind: 'observation', observed: '2026-09-10T00:00:00Z', fetched: ago(30), fresh_for: 315360000 },
    raster: { version: 3, min_zoom: 8, max_zoom: 8, bbox: [46, 40, 88, 56], detail: { bbox: [46, 40, 88, 56], max_zoom: 12 }, dated: 'day', places: true, versions: DAYS },
    about: names('Снимки приведены к одному виду и показаны по дням.'),
  });
const pointForecast = () => ({
  id: 'model', names: names('Служба прогнозов'), kind: 'forecast', position: [76.9, 43.2], issued: at(0), fetched: ago(30), fresh_for: 129600, status: 'current', source: source('model', 'Служба прогнозов'),
  fields: [{ id: 'temperature', names: names('Температура'), unit: '°C' }, { id: 'precipitation', names: names('Осадки'), unit: 'mm' }, { id: 'wind', names: names('Ветер'), unit: 'm/s' }, { id: 'humidity', names: names('Влажность'), unit: '%', calculated: true }],
  times: Array.from({ length: 12 }, (_, i) => ({ at: at(i + 1), values: { temperature: { value: i - 7.5 }, precipitation: { value: 1.2, since: at(i) }, humidity: { value: 71 }, ...(i ? { wind: { value: 4, from: 225 } } : {}) } })),
});
const GROUPS = [{ id: 'services', names: names('Услуги и учреждения') }, { id: 'transport', names: names('Транспорт') }, { id: 'nature', names: names('Природа') }, { id: 'live', names: names('Наблюдения и прогнозы') }];

const card = (o: Json) => ({ layer: 'quakes', category: { id: 'strong', names: names('Сильные'), color: '#d6336c' }, geometry: { type: 'Point', coordinates: [76.9455, 43.2389] }, position: [76.9455, 43.2389], bbox: null, observed: ago(12), until: null, props: [], source: source('quakes', 'Сейсмическая служба'), time: { kind: 'observation', observed: ago(12), fetched: ago(4), fresh_for: 7200 }, status: 'current', snapshot: false, page: null, ...o });

/** A picture of one colour. */
function png(r: number, g: number, b: number, a = 255, size = 64) {
  const crc = (buf: Buffer) => {
    let c = ~0;
    for (const x of buf) {
      c ^= x;
      for (let i = 0; i < 8; i++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0);
    }
    return ~c >>> 0;
  };
  const chunk = (type: string, data: Buffer) => {
    const head = Buffer.alloc(4);
    head.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const tail = Buffer.alloc(4);
    tail.writeUInt32BE(crc(body));
    return Buffer.concat([head, body, tail]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr.set([8, 6], 8);
  const row = Buffer.concat([Buffer.from([0]), Buffer.concat(Array.from({ length: size }, () => Buffer.from([r, g, b, a])))]);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(Buffer.concat(Array.from({ length: size }, () => row)))), chunk('IEND', Buffer.alloc(0))]);
}

export class FakeLayers {
  layers: Json[] = layers();
  preparing = false;
  offline = false;
  camera: 'ok' | 'down' = 'ok';
  /** Addresses asked for, for the test to look at. */
  catalogs = 0;
  objects: URLSearchParams[] = [];
  pictures = 0;
  /** Addresses of the pictures of a model and of the places asked for. */
  times: URLSearchParams[] = [];
  places: URLSearchParams[] = [];
  /** Versions of pictures without a time. */
  versions: string[] = [];

  async install(page: Page) {
    await page.route(/\/api\/v1\/catalog\?/, (r) => {
      this.catalogs += 1;
      if (this.offline) return r.abort('connectionrefused');
      return r.fulfill({ json: { preparing: this.preparing, groups: GROUPS, layers: this.layers } });
    });
    await page.route(/\/api\/v1\/catalog\/objects\?/, (r) => this.#objects(r));
    await page.route(/\/api\/v1\/sources\/[^/]+\/objects\/[^/?]+\?/, (r) => this.#card(r));
    await page.route(/\/api\/v1\/sources\/[^/]+\/forecast\?/, (r) => {
      this.places.push(new URL(r.request().url()).searchParams);
      return r.fulfill({ json: pointForecast() });
    });
    await page.route(/\/api\/v1\/sources\/[^/]+\/dates/, (r) =>
      r.fulfill({ json: { id: 'days', dated: 'day', places: true, days: DAYS.slice(1).map((d) => ({ ...d, tiles: 40, zoom: 12, cloud: 0.012, covered: 1 })) } }),
    );
    await page.route(/\/snapshot$/, (r) =>
      this.camera === 'ok'
        ? r.fulfill({ contentType: 'image/png', headers: { 'last-modified': new Date(Date.now() - 120_000).toUTCString() }, body: png(90, 110, 130, 255, 160) })
        : r.fulfill({ status: 503, json: { error: { code: 'source_unavailable', message: '' } } }),
    );
    await page.route(/\/api\/v1\/sources\/[^/]+\/images\//, (r) => {
      this.pictures += 1;
      const p = new URL(r.request().url()).searchParams;
      if (p.has('time')) this.times.push(p);
      else this.versions.push(new URL(r.request().url()).pathname.split('/')[6]!);
      return r.fulfill({ contentType: 'image/png', body: png(224, 49, 49, 120, 256) });
    });
  }

  #objects(r: Route) {
    const p = new URL(r.request().url()).searchParams;
    this.objects.push(p);
    if (this.offline) return r.abort('connectionrefused');
    const q = p.get('q')?.toLowerCase();
    const layers: Json = {};
    for (const item of p.get('layers')!.split(',')) {
      const [id, only] = item.split(':') as [string, string?];
      if (id === 'storms') {
        const shape = (part: string, color: string, coordinates: unknown, type = 'line') => ({ type, id: `nolo-${part}`, name: 'Nolo', category: part, color, coordinates });
        layers[id] = { total: 1, truncated: false, marks: [{ at: [76.9455, 43.2389], n: 1, id: 'nolo', name: 'Nolo', category: 'h3', color: '#e8590c' }], shapes: [
          shape('cone', '#7048e8', [[[[76.9455, 43.2389], [76.93, 43.252], [76.96, 43.252], [76.9455, 43.2389]]]], 'area'),
          shape('behind', '#868e96', [[[76.96, 43.23], [76.9455, 43.2389]]]), shape('ahead', '#7048e8', [[[76.9455, 43.2389], [76.945, 43.252]]]),
        ] };
      } else if (id === 'quakes') {
        const all = [
          { at: [76.9455, 43.2389], n: 1, id: 'us/7000', name: 'Сильный толчок', category: 'strong', color: '#d6336c', size: 34 },
          { at: [76.93, 43.243], n: 1, id: 'us7001', name: 'Слабый толчок', category: 'weak', color: '#f59e0b', size: 20 },
        ];
        const marks = all.filter((m) => (!only || only.split('+').includes(m.category)) && (!q || m.name.toLowerCase().includes(q)));
        layers[id] = { total: marks.length, truncated: false, marks, shapes: [] };
      } else if (id === 'weather') layers[id] = { total: 1, truncated: false, marks: [{ at: [76.96, 43.236], n: 1, id: 'UAAA', name: 'Алматы', category: null, color: null }], shapes: [] };
      else if (id === 'cameras') layers[id] = { total: 1, truncated: false, marks: [{ at: [76.95, 43.236], n: 1, id: 'cam1', name: 'Камера на перевале', category: null, color: null }], shapes: [] };
      else {
        const shift = (id.length % 5) * 0.002;
        const marks = [
          { at: [76.94 + shift, 43.2435], n: 1, id: 'n1', name: `Первый (${id})`, category: only?.split('+')[0] ?? 'school', color: null },
          { at: [76.95 + shift, 43.2425], n: 37, id: null, bounds: [76.945 + shift, 43.24, 76.955 + shift, 43.245], by: id === 'education' ? { school: 20, kindergarten: 12, college: 4 } : undefined },
        ].filter((m) => !q || (m.name ?? '').toLowerCase().includes(q));
        layers[id] = { total: marks.reduce((s, m) => s + m.n, 0), truncated: id === 'food', marks, shapes: [] };
      }
    }
    return r.fulfill({ json: { layers } });
  }

  #card(r: Route) {
    const [source, , object] = new URL(r.request().url()).pathname.split('/').slice(4).map(decodeURIComponent);
    if (this.offline) return r.abort('connectionrefused');
    if (source === 'cameras')
      return r.fulfill({ json: card({ id: object, layer: 'cameras', names: names('Камера на перевале'), category: null, position: [76.95, 43.236], observed: null, snapshot: true, page: 'https://roads.example.kz/cam1', source: { id: 'cameras', name: 'Дорожная служба', license: 'LicenseRef-owner', attribution: 'Дорожная служба', url: 'https://example.org/licence' } }) });
    if (source === 'storms')
      return r.fulfill({ json: card({ id: object, layer: 'storms', names: names('Nolo'), category: { id: 'h3', names: names('Ураган (тайфун), категория 3'), color: '#e8590c' }, until: ago(-1200), props: [{ id: 'wind', names: names('Ветер'), unit: 'm/s', value: 51 }, { id: 'wind_24', names: names('Прогноз: ветер через 24 ч'), unit: 'm/s', value: 57 }], source: { id: 'storms', name: 'NHC', license: 'LicenseRef-NWS-public-domain', attribution: 'NOAA/NWS National Hurricane Center', url: 'https://example.org/licence' } }) });
    if (object !== 'us/7000') return r.fulfill({ status: 404, json: { error: { code: 'not_found', message: '' } } });
    return r.fulfill({
      json: card({
        id: object, names: names('Сильный толчок'),
        props: [{ id: 'magnitude', names: names('Магнитуда'), unit: null, value: 5.4 }, { id: 'depth', names: names('Глубина'), unit: 'km', value: 12.5 }, { id: 'sky', names: names('Небо'), unit: null, value: 'SCT040', texts: names('рассеянная облачность') }, { id: 'felt', names: names('Ощущалось'), unit: null, value: true }],
      }),
    });
  }
}
