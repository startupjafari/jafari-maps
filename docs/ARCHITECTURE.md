# Jafari Maps: архитектура и контракты

Документ обязателен для всех компонентов. Менять контракт можно только вместе со всеми, кто им пользуется.

## Принципы

1. Ключевые технологии свои. Запрещены Google Maps, Mapbox, MapLibre, Leaflet, OSRM, Valhalla, GraphHopper, Nominatim,
   Photon, Planetiler, tippecanoe, osmium, GDAL, S2/H3, а также библиотеки, которые делают нашу работу за нас
   (Lucene/Tantivy для поиска, готовые CH, earcut/lyon, MVT). Разрешены языки, wgpu, базы данных, HTTP, сжатие,
   криптография, разбор шрифтов, React.
2. Никаких заглушек и выдуманных данных. Чего нет — того нет в интерфейсе, либо честно показано «источник не подключён».
3. Данные обрабатываются потоково: сборка страны должна укладываться в 4 ГБ памяти.
4. Вход не доверенный: повреждённый файл или запрос — ошибка, не паника.
5. Всякая строка интерфейса — сразу на kk, ru, en.
6. Заявления о скорости — только с воспроизводимым замером.

## Поток данных

```
PBF ──► geobuild ──► features.jgf ──► geobuild (тайлы) ──► tiles.jgf ──► maps-server ──► mapengine (wasm / native)
 │                        └────────► geosearch ─────────► search.jgf ──►      │
 └────► routing ───────────────────────────────────────► graph.jgf ───►      └──► SDK, Web, Desktop, Mobile
```

| Каталог | Что это |
|---|---|
| `crates/geocore` | координаты, проекция, геодезия, модель объектов, классы |
| `crates/geoformat` | контейнер `.jgf`, кодеки объектов и тайлов |
| `crates/geosource` | загрузка источников, лицензии, чтение PBF |
| `crates/geobuild` | OSM → `features.jgf` → `tiles.jgf` |
| `crates/geofusion` | слияние OSM с другими источниками, см. [GEOFUSION.md](GEOFUSION.md) |
| `crates/hexgrid` | шестиугольники с индексами H3, своя реализация, см. [ANALYTICS.md](ANALYTICS.md) |
| `crates/mappackage` | пакеты карт, см. [PACKAGES.md](PACKAGES.md) |
| `crates/dataengine` | внешние источники данных, см. [DATA_ENGINE.md](DATA_ENGINE.md) |
| `crates/datahub` | подготовка пакетов для закрытых сетей, см. [DATA_HUB.md](DATA_HUB.md) |
| `crates/routing` | граф дорог, маршруты, манёвры |
| `crates/geosearch` | индекс, поиск, геокодирование |
| `crates/mapengine` | движок отображения (wgpu), без привязки к платформе |
| `crates/mapengine-wasm`, `packages/maps-sdk` | браузерная сборка и TypeScript SDK `@jafari/maps` |
| `crates/planet` | карты других тел: каталог источников, пересчёт проекций, слои, миссии, см. [MOON.md](MOON.md) |
| `crates/tilepack` | PMTiles, MBTiles, COG и 3D Tiles для обмена с другими программами |
| `crates/maps-server` | HTTP API, доступ, аудит, раздача Web |
| `crates/jmaps` | командная строка: загрузка, сборка, проверка, сервер |
| `apps/web` | Jafari Maps Web |

## Наборы данных на диске

```
<data>/sources/<источник>/<регион>/<версия>/…            исходные файлы
<data>/datasets/<регион>/<версия>/manifest.json           + features.jgf tiles.jgf graph.jgf search.jgf
<data>/datasets/<регион>/current                          текст: имя действующей версии
```

`manifest.json`:

```json
{ "schema": 1, "id": "kazakhstan", "version": "261221", "names": {"kk": "Қазақстан", "ru": "Казахстан", "en": "Kazakhstan"},
  "bbox": [46.4, 40.5, 87.3, 55.5], "min_zoom": 0, "max_zoom": 14, "created": "2026-12-22T00:00:00Z",
  "sources": [{ "id": "osm", "version": "261221", "timestamp": 1797888171, "sequence": 4989, "license": "ODbL-1.0",
                "attribution": "© OpenStreetMap contributors", "url": "https://www.openstreetmap.org/copyright" }],
  "files": { "tiles.jgf": { "bytes": 1, "blake3": "…" } } }
```

`files` перечисляет только то, что действительно построено; сервер включает возможности по этому списку.

**Лицензии.** Файлы, построенные из OSM, — производная база данных под ODbL 1.0: при публичном распространении
она остаётся под ODbL, а на карте обязательна подпись `© OpenStreetMap contributors`. Это не касается нашего кода.
Источник без записи о лицензии сборка не принимает.

### Договорённости о `features.jgf`

- Атрибуты: `name`, `name:*`, `alt_name`, `old_name`, `int_name`, `short_name`, `official_name`, `ref`, `addr:*`, `phone`,
  `contact:*`, `website`, `opening_hours`, `operator`, `brand`, `cuisine`, `population`, `admin_level`, `capital`, `ele`,
  `height`, `min_height`, `building:levels`, `building:min_level`, `layer`, `bridge`, `tunnel`, `oneway`, `surface`,
  `wikidata`, `intermittent`; исходный подтип хранится как `kind=<ключ>=<значение>` (например `kind=amenity=cafe`).
- Границы (`*_BORDER`) хранятся полигонами с `admin_level`: по ним поиск определяет регион. В тайлах это линии.
- Здание с адресом — один объект `BUILDING` с `addr:*`; организация в здании-полигоне — отдельный объект класса Poi
  (точка внутри полигона, тот же `FeatureId`), если у здания есть и то и другое.
- Точка адреса без иного смысла — `HOUSE_NUMBER`.

## Интерфейсы библиотек (Rust)

```rust
// geobuild
pub fn build_features(pbf: &Path, out: &Path, meta: &str, progress: &(dyn Fn(&str, f32) + Sync)) -> anyhow::Result<Stats>;
pub fn build_tiles(features: &Path, out: &Path, opts: &TileOptions, progress: …) -> anyhow::Result<Stats>;
// routing
pub fn build(pbf: &Path, out: &Path, meta: &str, progress: …) -> anyhow::Result<Stats>;
impl Router { pub fn open(&Path) -> Result<Self>; pub fn route(&self, &RouteRequest) -> Result<RouteResponse, RouteError>; } // Send + Sync
// geosearch
pub fn build(features: &Path, out: &Path, meta: &str, progress: …) -> anyhow::Result<Stats>;
impl SearchIndex { pub fn open(&Path) -> Result<Self>; pub fn search(&self, &SearchQuery) -> Result<Vec<Hit>>;
                   pub fn reverse(&self, Coord, lang: &str, limit: usize) -> Result<Vec<Hit>>; }                          // Send + Sync
```

Типы запросов и ответов реализуют serde и совпадают с JSON ниже; сервер их не перекладывает.

## HTTP API v1

Координаты в JSON — `[долгота, широта]` в градусах; расстояния — метры; время — секунды. Ошибка —
`{"error":{"code":"no_route","message":"…"}}` с подходящим кодом HTTP. `lang` — `kk | ru | en`.

| Запрос | Ответ |
|---|---|
| `GET /api/v1/datasets` | `[{id, version, names, bbox, min_zoom, max_zoom, attribution: [{text,url}], capabilities: ["tiles","search","routing"]}]` |
| `GET /api/v1/tiles/{dataset}/{version}/{z}/{x}/{y}` | блоб тайла (`application/x-jafari-tile`), неизменяемый кэш; 204 — пусто |
| `GET /api/v1/search?q=&lang=&lat=&lon=&limit=&bbox=` | `{hits: [Hit]}` — подходит и для подсказок при вводе |
| `GET /api/v1/reverse?lat=&lon=&lang=&limit=` | `{hits: [Hit]}` |
| `GET /api/v1/features/{dataset}/{id}` | карточка: `{id, class, name, names, position, bbox, address, attrs}` |
| `POST /api/v1/route` | `RouteResponse` |
| `GET /healthz`, `/readyz`, `/metrics` | состояние, метрики Prometheus |

```jsonc
// Hit
{ "id": "w123", "class": "cafe", "name": "…", "address": "ул. Абая 10, Алматы", "position": [76.9, 43.2],
  "bbox": [w, s, e, n] /* или null */, "distance": 120.5 /* или null */, "score": 0.93 }
// RouteRequest
{ "profile": "car | foot | bicycle | truck", "points": [[lon,lat], …] /* 2..25 */, "alternatives": 2, "lang": "ru",
  "avoid": ["motorway","unpaved","ferry"], "depart_bearing": null,
  "vehicle": null /* только truck, см. P0_PLATFORM.md */ }
// RouteResponse
{ "routes": [{ "distance": 1234.5, "duration": 321.0, "geometry": [[lon,lat], …], "bbox": [w,s,e,n],
   "legs": [{ "distance":…, "duration":…, "steps": [{ "maneuver": "depart|arrive|turn|continue|roundabout|merge|ramp|uturn",
      "modifier": "left|right|slight_left|slight_right|sharp_left|sharp_right|straight|null", "exit": null,
      "name": "пр. Аль-Фараби", "ref": "A-2", "distance":…, "duration":…, "position": [lon,lat],
      "geometry_index": 17, "bearing_after": 90, "instruction": "Поверните направо на пр. Аль-Фараби" }] }] }],
  "waypoints": [{ "position": [lon,lat], "distance": 3.2 /* сдвиг до дороги */, "name": "…" }] }
```

Id объекта текстом: `n|w|r|o` + номер (`FeatureId`). Пробок в данных нет: `duration` — по разрешённым скоростям и
типу дороги, интерфейс обязан так и писать.

### Доступ

`POST /api/v1/auth/{setup,login,logout}`, `GET /api/v1/auth/me`; браузер — cookie `HttpOnly; SameSite=Strict`, интеграции —
`Authorization: Bearer jmk_…`. Роли: `owner > admin > editor > viewer`. Данные организации (`org`) изолированы.

| Запрос | Роль |
|---|---|
| `GET/POST /api/v1/users`, `PATCH/DELETE /api/v1/users/{id}` | admin |
| `GET/POST /api/v1/keys`, `DELETE /api/v1/keys/{id}` | admin; ключ показывается один раз, хранится хэш; поля `scopes`, `rate_per_min`, `allowed_origins`, `expires_at` |
| `GET /api/v1/audit?before=&limit=` | admin |
| `GET/POST/PATCH/DELETE /api/v1/places[/{id}]` | свои избранные места `{id,name,note,position,color,created}` |
| `GET/POST /api/v1/layers`, `GET/PUT/DELETE /api/v1/layers/{id}` | пользовательские слои, тело — GeoJSON FeatureCollection |

Настройка `public_access` решает, доступны ли карта, поиск и маршруты без входа. Запросы координат и поиска в журналы
не пишутся: ни в аудит, ни в access-лог.

## SDK `@jafari/maps` (TypeScript)

```ts
export function createMap(o: MapOptions): Promise<JafariMap>;
interface MapOptions { container: HTMLElement; baseUrl: string; dataset: DatasetInfo; apiKey?: string;
  center?: LngLat; zoom?: number; bearing?: number; pitch?: number; theme?: 'dark'|'light'; language?: 'kk'|'ru'|'en';
  interactive?: boolean; reducedMotion?: boolean }
type LngLat = [number, number];
interface Camera { center: LngLat; zoom: number; bearing: number; pitch: number }
interface JafariMap {
  camera(): Camera; isMoving(): boolean; jumpTo(c: Partial<Camera>): void; easeTo(c: Partial<Camera>, ms?: number): void; flyTo(c: Partial<Camera>): void;
  fitBounds(b: [number,number,number,number], o?: { padding?: number | Padding; maxZoom?: number }): void;
  setPadding(p: Padding): void; project(p: LngLat): [number,number]; unproject(p: [number,number]): LngLat;
  queryFeatures(point: [number,number], radius?: number): PickedFeature[];        // {id, class, name, layer, position}
  setTheme(t): void; setLanguage(l): void; setGroupVisible(group: 'poi'|'buildings'|'labels'|'transit'|'landcover', on: boolean): void;
  setBuildings3d(on: boolean): void; setProjection(p: 'mercator'|'globe'): void;
  setOverlay(id: string, o: Overlay | null): void;     // {type:'line'|'fill'|'points', coordinates, color, width?, outline?, opacity?, order?}
  addMarker(o: { position: LngLat; element: HTMLElement; anchor?: 'center'|'bottom'; draggable?: boolean; onDragEnd?(p: LngLat): void }): Marker;
  on<E extends keyof MapEvents>(e: E, f: (v: MapEvents[E]) => void): () => void;  // load idle move moveend click dblclick contextmenu hover error
  stats(): { fps: number; frameMs: number; tiles: number; gpuMemory: number; backend: string }; resize(): void; destroy(): void;
}
```

Zoom — вещественный 0..22, тайл 512 CSS-пикселей на своём масштабе; данные выше `max_zoom` растягиваются.

## Открытые данные

Каталог слоёв, источники и пакеты слоёв — [P1_OPEN_DATA.md](P1_OPEN_DATA.md).

## Рельеф

Контракты слоя рельефа — [TERRAIN.md](TERRAIN.md).

## Порты и каталоги

Сервер — 9200, dev-сервер Web — 9210. Локальные данные — `.deploy/data`. Запуск — только через `deploy.sh`.
