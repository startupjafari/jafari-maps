# @jafari/maps

Карта Jafari Maps для веб-приложений: свой движок на Rust (WebGPU, запасной путь — WebGL2) и клиент API.
Работает с вашим сервером Jafari Maps и ни к чему больше не обращается: шрифты и значки внутри пакета, адресов в интернете
в нём нет. Поэтому всё ниже работает и в закрытой сети.

## Подключение

Пакет лежит в репозитории и не опубликован в npm. В монорепозитории — `"@jafari/maps": "workspace:*"`; отдельному проекту —
`pnpm build:sdk && pnpm --filter @jafari/maps pack`, затем установка полученного `.tgz` с диска. Нужен сборщик, который понимает
`new URL('…', import.meta.url)` (Vite, Rollup, webpack 5), или просто раздача каталога `dist`.

## Карта

```ts
import { createClient, createMap } from '@jafari/maps';

const baseUrl = 'http://maps.local:9200';
const sets = await createClient({ baseUrl }).datasets();
const map = await createMap({
  container: document.getElementById('map')!, // у элемента должны быть размеры
  baseUrl,
  dataset: sets.find((d) => d.composite) ?? sets[0]!, // карта мира, если она есть на сервере, иначе первый набор
  theme: 'light',
  language: 'kk',
});
map.on('click', (e) => console.log(e.lngLat, e.features[0]?.name));
map.flyTo({ center: [71.43, 51.13], zoom: 15 });
// …
map.destroy();
```

Без сборщика, с любого сервера в той же сети:

```html
<div id="map" style="height: 100vh"></div>
<script type="module">
  import { createClient, createMap } from '/maps/index.js'; // каталог dist
  const baseUrl = 'http://maps.local:9200';
  const sets = await createClient({ baseUrl }).datasets();
  await createMap({ container: document.getElementById('map'), baseUrl, dataset: sets.find((d) => d.composite) ?? sets[0] });
</script>
```

Если приложение открыто не с самого сервера карт, нужен ключ API, в котором разрешён адрес приложения (`apiKey` в `createMap`):
без него браузер не пропустит запросы. Как создать ключ — в `docs/API.md`.

## Точки и группы

```ts
map.setOverlay('shops', {
  type: 'points',
  coordinates: shops.map((s) => [s.lng, s.lat]),
  color: '#3563e9',
  outline: { color: '#ffffff', width: 2 },
  cluster: { radius: 50, minPoints: 3 }, // или просто true
});

map.on('click', (e) => {
  const hit = map.queryOverlays(e.point)[0];
  if (hit?.type === 'cluster') map.flyTo({ center: hit.position, zoom: hit.zoom! });
  if (hit?.type === 'point') open(shops[hit.index!]);
});
map.setOverlayOpacity('shops', 0.6);
map.setOverlay('shops', null); // убрать
```

`queryOverlays` находит и линии, и области: проверяйте `type`. Группы считает движок. Линии и области — `type: 'line'` и `'fill'`, свои элементы HTML — `map.addMarker`.

Снимок того, что на карте (без элементов HTML; источники данных подпишите сами): `const jpeg = await map.snapshot('image/jpeg', 0.9)`.

Готовые отметки сервера и растровые слои:

```ts
map.setOverlay('banks', {
  type: 'points',
  coordinates: marks.map((m) => m.at),
  counts: marks.map((m) => m.n), // больше 1 — круг с числом
  colors: marks.map((m) => m.color),
  icons: marks.map(() => 'bank'), // OVERLAY_ICONS или имя класса карты; '' — без значка
  labels: marks.map((m) => m.name), // названия у точек; подписи карты их обходят, '' — без названия
  color: '#1f8296',
  outline: { color: '#ffffff', width: 2 },
});

map.setImageOverlay('rain', {
  url: (z, x, y) => `/api/v1/sources/rain/images/3/${z}/${x}/${y}`, // только тот же сервер
  minZoom: 3, maxZoom: 6, bounds: [46, 40, 88, 56], opacity: 0.6,
  // detail: { bounds: [66, 42, 72, 46], maxZoom: 9 } — часть, где тайлы глубже; fade: [5.5, 6.5] — появляется между этими масштабами
});

// тело на земле: три угла каждого треугольника и высота каждого угла в метрах; снаружи углы идут против часовой стрелки
map.setOverlay('house', { type: 'solid', coordinates: corners, heights, color: '#f3d9b1' });

map.setClassOpacity(['river', 'lake'], 0.3); // имена — CLASS_NAMES; 0 — скрыть, 1 — вернуть
```

## Оформления, цвета, прозрачность, слабые устройства

```ts
map.setStyle('terrain'); // midnight, light, satellite, tactical, terrain, mono; снимок для satellite подключают сами: setImageOverlay
map.setProfile('performance'); // balanced, ultra
map.setAtmosphere({ haze: true, stars: true, sun: 'now' }); // sun: 'off', 'now' или дата; звёзды требуют указать источник, см. NOTICE.md
map.setSatellites(orbits); // элементы орбит; места считает карта. Самолёты — map.setAircraft(fixes)
map.chooseFlyer({ kind: 'satellite', key: 25544 }); // кольцо и путь; map.flyer(…) — где он сейчас
map.setSpin(3); // градусы в секунду, только на глобусе; любое движение камеры останавливает
map.setPalette({
  light: { ocean: '#a8d5ff', lake: '#a8d5ff', motorway: { color: '#ffb347', outline: '#d98a1f' }, city: { label: '#222244' } },
  dark: { land: '#101418' },
});
map.setPalette(null); // цвета Jafari Maps
map.setGroupOpacity('buildings', 0.5); // poi, buildings, labels, transit, landcover
map.setDisputedBorders('dashed'); // как их отмечает источник; сначала 'solid'
```

Имена — в `PALETTE_NAMES`. Опечатка в имени или цвете — `TypeError`, карта остаётся прежней.

`setPalette` ложится поверх оформления, `setTheme` его снимает.

Если до карты страница ждёт что-то ещё, вызовите `warmUp()` сразу: движок загрузится и скомпилируется заранее.

`quality: 'auto'` (по умолчанию) снижает чёткость движущейся карты, если видеокарта не успевает, и возвращает её, когда может; `'high'` не
снижает никогда, `'low'` сразу бережёт память и видеокарту. Что происходит сейчас — `map.stats().pixelRatio`.

## Клиент API

Работает без карты, в браузере и в Node 24:

```ts
import { createClient, MapsApiError } from '@jafari/maps/client';

const api = createClient({ baseUrl: 'http://maps.local:9200', apiKey: process.env.MAPS_KEY });

const [place] = await api.search({ q: 'Абай көшесі 10', near: [71.43, 51.13], lang: 'kk' });
const [address] = await api.reverse({ at: [71.43, 51.13], limit: 1 });

const { routes } = await api.route({
  profile: 'truck',
  points: [[71.43, 51.13], [73.1, 49.8]],
  vehicle: { height: 4, weight: 38, axle_load: 10 }, // только для truck; без него — типовой грузовик
});

const [height] = await api.elevation({ points: [[77.08, 43.05]] }); // null, если данных нет
```

Набор `world` — обзорная карта мира и все установленные страны вместе. Поиск по нему говорит в `dataset`, из какой страны находка, маршрут
через границу перечисляет `crossings`, а карточке нужно место, где объект найден: `api.feature({ dataset: 'world', id, near: hit.position })`.
Правила — в `docs/WORLD.md`.

Отмена и ошибки:

```ts
const stop = new AbortController();
try {
  await api.search({ q }, { signal: stop.signal });
} catch (e) {
  if (e instanceof MapsApiError) {
    // code — от сервера (`rate_limited`, `no_route`, …) или `network`, `timeout`, `bad_response`
    if (e.code === 'rate_limited') await wait(e.retryAfter ?? 1);
  } else throw e; // AbortError: отменили вы
}
```

Ключ API, вставленный в страницу, виден каждому посетителю: для браузера берите ключ, ограниченный адресом приложения.

Полные типы — в `src/types.ts` и `src/client.ts`, устройство движка — `docs/MAP_ENGINE.md`, API сервера — `docs/API.md`.

## Разработка

```sh
pnpm build:sdk                            # wasm и TypeScript
pnpm --filter @jafari/maps test           # быстрые тесты
pnpm --filter @jafari/maps test:browser   # настоящий браузер, см. начало test/browser.mjs
```
