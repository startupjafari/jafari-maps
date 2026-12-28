# Jafari Moon: контракты

Модуль карт других небесных тел; первое — Луна. Дополняет [ARCHITECTURE.md](ARCHITECTURE.md), [TERRAIN.md](TERRAIN.md), [WORKING_RULES.md](WORKING_RULES.md): их
принципы действуют (своё ядро, без заглушек и выдуманных данных, kk/ru/en сразу, вход не доверенный, WebGL 2 обязателен). Земля работает как раньше: без тела в
манифесте всё прежнее, картинка Земли побайтно та же. Менять контракт — только вместе со всеми, кто им пользуется, и с записью в разделе 9.

## 1. Тело и системы координат

`geocore::body` (готово): `Body { id, radius, crs, sphere }`, `BODIES`, `Frame::{Main, North, South}`. Луна — сфера 1 737 400 м, `IAU_2015:30100`, система
Mean Earth/polar axis, широта планетоцентрическая, долгота **на восток, −180…180**. Источники с долготой 0…360 или на запад переводятся при чтении, тест обязателен.
Высоты — метры от этой сферы (не «над уровнем моря»). Марс, Меркурий, Венера — новая строка в `BODIES` и свой набор данных; ни один модуль не сравнивает `id` тела с
`"moon"`, всё отличие — в данных набора. Земные величины (WGS 84, приливы дня, `sun.rs` Земли, SGP4) к другим телам не применяются.

**Полюса.** Меркатор кончается на 85,05°. Для сферы это обходится точно: рамка (`Frame`) — поворот, после которого полюс лежит в точке 0, 0. Та же сетка тайлов, рельеф, камера
работают в рамке без изменений.

- `Main` — вся поверхность до 85°. `North`, `South` — вся поверхность на масштабах 0–4 и подробно там, где истинная широта ≥ 60° по модулю.
- Наружу (SDK, API, URL, поиск, наложения, события) — **только истинные координаты и истинный азимут**. Рамку выбирает движок/SDK: вход в полярную при |широта| > 75°, выход при < 70°
  (гистерезис), без видимого скачка: положение, азимут, масштаб на местности (м на пиксель) сохраняются. `Body`, `Frame::north` дают всё нужное.
- На целом глобусе в `Main` полярные шапки (>85°) рисуются настоящими данными из тайлов полярной рамки, а не заливкой.

## 2. Набор данных

`<data>/datasets/moon/<версия>/`, обычный `manifest.json` + поле `"body": "moon"` (нет поля — `earth`). В составной `world` набор не входит. `bbox` = `[-180,-90,180,90]`. Файлы:

| Файл | Что |
|---|---|
| `terrain.jgf`, `terrain-north.jgf`, `terrain-south.jgf` | высоты, формат RAST как есть (`geoformat::raster`, 257×257, ±12 км хватает) |
| `tiles.jgf`, `tiles-north.jgf`, `tiles-south.jgf` | вектор: имена МАС, границы — формат TILE как есть, новые классы раздела 3 |
| `search.jgf`, `features.jgf` | поиск и карточки, строятся штатными `geosearch`, `geobuild` |
| `<слой>-<рамка>.pmtiles` | картинки слоёв, 256 px, WebP или PNG, PMTiles v3 |
| `<слой>-<рамка>.values.jgf` | настоящие числа слоя для ответа в точке: формат RAST; истинное значение = хранимое × `scale` + `offset` |
| `layers.json` | каталог слоёв (ниже) |
| `objects.json` | дополнение к карточкам: размеры, глубины, геология, снимки, миссии, у каждого факта источник |
| `missions.json` | посадки и маршруты луноходов |
| `ephemeris.json` | таблицы положения Солнца и Земли относительно Луны + срок действия; орбиты аппаратов, если есть, со сроком |
| `photos/…` | снимки объектов с подписью и лицензией |

`layers.json`: массив
```jsonc
{ "id": "lro-wac", "group": "imagery|relief|geology|minerals|ice|hydrogen|temperature|gravity|light|places",
  "names": {"kk","ru","en"}, "description": {"kk","ru","en"},
  "frames": {"main": {"min_zoom":0,"max_zoom":6}, "north": {…}, "south": {…}},      // нет рамки — нет покрытия
  "coverage": "global | |lat|>=65 | …", "default_opacity": 1, "base": true,         // base: взаимоисключающая основа
  "legend": {"kind":"ramp","unit":"K","stops":[[40,"#…"],…]} /* или {"kind":"classes","items":[{"color","names","code"}]} или null */,
  "values": {"scale":0.01,"offset":0,"unit":"K","decimals":0} /* или null */,
  "resolution_m": 118, "acquired": ["2009-07-13","2014-03-01"], "published": "2014-03",
  "source": {"id":"lola-gdr","product":"LDEM_128","url":"…","citation":"…","license":"…","attribution":"…"},
  "processing": {"kk","ru","en"},  "caveat": {"kk","ru","en"} | null }
```
`caveat` обязателен, где данные легко понять неверно: «признаки льда», а не «лёд»; водород по нейтронам — косвенно; модель освещённости — расчёт.

Источник без записи в `geosource::registry` (лицензия, подпись) сборка не принимает. Работы NASA/USGS/IAU — подпись по просьбе источника; JAXA — свои условия, проверить и записать дословно.

## 3. Классы объектов

Новые классы `geocore::schema` (только добавлением в конец, старые номера не меняются): по типам МАС — `crater, mare, mons, vallis, rima, rupes, lacus, sinus, palus, oceanus, planitia,
dorsum, catena, promontorium, planet_feature` (прочее; тип хранится атрибутом `kind=iau=<код>`), а также `landing_site`, `rover_track`. Важность подписи — по диаметру.
Атрибуты: `diameter_m`, `iau:id`, `origin`, `approved`, `quad`.

## 4. HTTP

| Запрос | Ответ |
|---|---|
| `GET /api/v1/datasets` | у записи поле `body`; `terrain.frames`, `frames` — есть ли полярные файлы; `terrain.max_zooms` — глубина рельефа по рамкам |
| `GET /api/v1/tiles/{ds}/{v}/{z}/{x}/{y}?frame=north`, `/terrain/…?frame=` | как прежде; без `frame` — `main` |
| `GET /api/v1/planets/{body}` | `{body:{id,radius,crs}, dataset, layers:[…layers.json], missions: bool, ephemeris:{from,to}|null}`; 404 — набора нет |
| `GET /api/v1/planets/{body}/layers/{id}/{frame}/{version}/{z}/{x}/{y}` | картинка, неизменяемый кэш, 204 — пусто |
| `POST /api/v1/planets/{body}/values` `{points:[[lon,lat]…≤512], layers:[id…≤16]}` | `{values:{id:[число|null…]}}` |
| `POST /api/v1/elevation` `&dataset=moon` | как прежде; полюса — из полярных файлов |
| `POST /api/v1/planets/{body}/measure` `{kind:"line|area|profile|crater", points}` | длина по дуге большого круга, площадь (`Body::area`), профиль, вал/дно/глубина с методом и погрешностью |
| `GET /api/v1/planets/{body}/objects/{id}` | карточка: каждый факт `{value, unit, source, confidence:"measured|derived|catalogue"}` или отсутствует |
| `GET /api/v1/planets/{body}/{missions,ephemeris}` | содержимое файлов |
| `GET /api/v1/search?dataset=moon&q=` | прежний поиск; координаты вида `20.19 N 30.77 E`, `-43.3 -11.2` разбирает веб |

Права те же, что у карты (`public_access`, ключи). Новые запросы — в `docs/openapi.yaml`.

## 5. Движок и SDK

`DatasetInfo.body?: {id, radius}`; `createMap` при теле ≠ Земля передаёт движку радиус и включает рамки. Требования:

- Масштаб тайла относится к окружности тела: размеры в метрах (рельеф, `ScaleBar`, тени, уклоны, высота камеры) берут радиус тела, а не константу Земли.
- Глобус Луны выпуклый и подробный: рельеф виден и на глобусе (затенение по настоящим уклонам и Солнцу), переход в плоскость не должен искажать; воздух, облака, сумерки, ночные огни
  у тела без атмосферы не рисуются, терминатор резкий.
- SDK: `setSunVector({subsolar, earth?})` — освещение по поданной точке, не по земным формулам; `setPlanetLayer(id, {url(frame,z,x,y), frames, opacity, order}|null)`; `setReliefShadows(on)` —
  тени рельефа на рельеф; `setBodyInSky({id:'earth', subpoint, angularSize, phase, picture})`; `flight(path)` — полёт над поверхностью. Картинки слоёв живут в рамках.
- `project`, `unproject`, `elevation`, наложения, метки, выбор — истинные координаты в любой рамке.
- Пределы WebGL 2 и `prefers-reduced-motion` — как в P2_IMMERSIVE. Профиль `performance` — без теней рельефа.
- Скорость: цель 60 кадров/с на встроенной видеокарте в движении; в движении картинки поверхности (`render/raised.rs`) рисуются с меньшей чёткостью. Земли это не касается без отдельного решения.

## 6. Веб

`apps/web/src/features/planet/` — отдельный ленивый кусок; земной экран получает только переключатель «Земля / Луна». Адрес: `#body=moon&at=lat,lon,zoom,bearing,pitch`, дальше свои ключи (`pl` слои,
`po` объект, `t` время). Земные функции (маршруты, погода, самолёты, Nano) на Луне не показываются. DESIGN.md обязателен, телефон 390 px — тоже. Слова: «высота от среднего радиуса Луны», «местное солнечное время».
Нет данных — «в этом наборе нет», нет факта в карточке — «нет данных», без догадок. Набор Луны не установлен — переключатель показывает, как поставить пакет, а не пустой шар.

## 7. Загрузка, сборка, автономность

`crates/planet` (новый): каталог продуктов, загрузка, проверка, чтение PDS3/PDS4 IMG, GeoTIFF/COG, пересчёт проекций и рамок, пирамиды, запись файлов раздела 2, манифест. `crates/tilepack` (новый): PMTiles v3, MBTiles,
COG, экспорт 3D Tiles. Команды — `jmaps moon {plan,fetch,import,build,check,layers}`; `plan` честно называет размер до загрузки. Пакеты — прежние `.jmp` (подпись Ed25519, BLAKE3, разница версий), новые имена файлов туда входят.
Без сети работает всё, кроме `fetch`.

**Продукты по ступеням** (`jmaps moon fetch --tier`): `small` — до 600 МБ загрузки в сумме, вся Луна грубо; `standard` — мозаики 100 м, LOLA 118 м и полярные; `full` — местные снимки NAC и DTM. Всё выше `small` — **только после «да» владельца**.

## 8. Кто за что отвечает

Каждый агент работает в своём worktree и ветке, коммитит туда (без push, merge делает координатор) и меняет только своё.

| № | Ветка | Своё |
|---|---|---|
| 1 ядро | `moon/core` | `geocore` (body, schema), `mapengine/src/{camera,cover,relief,picture}.rs`, `engine/`, `mapengine-wasm`, `packages/maps-sdk` (рамки, радиус, `setPlanetLayer`) |
| 2 данные | `moon/data` | `crates/planet/src/{catalog,fetch,check}*`, `geosource::registry`, `docs/MOON_SOURCES.md` |
| 3 обработка | `moon/process` | `crates/planet/src/{read,warp,build,names}*`, `jmaps moon` |
| 4 вид | `moon/visual` | `mapengine/src/effects/*` и `shaders/*` новые для тел, `render/raised.rs`, вызовы SDK раздела 5 о Солнце, Земле, тенях, полёте |
| 5 веб | `moon/web` | `apps/web/src/features/planet`, `i18n/planet.*`, переключатель |
| 6 наука | `moon/science` | `crates/planet/src/{science,missions,ephemeris}*`: слои, легенды, `objects.json`, `missions.json`, `ephemeris.json` |
| 7 автономность | `moon/offline` | `crates/tilepack`, `maps-server/src/{planet*,api/planets.rs}`, поле `body` манифеста, пакеты, `openapi.yaml` |
| 8 интеграция | `moon/integrate` | после слияния: стенд 9280, сквозные тесты, замеры, `deploy.sh`, документация |

**Машина.** Поверх WORKING_RULES: память 12 ГБ на всех. Каждый `cargo build|test|clippy` — через `flock ~/projects-me/jafari-maps/.deploy/moon-cargo-<1|2>.lock` (выберите замок: нечётный номер агента — 1, чётный — 2), `CARGO_BUILD_JOBS=3`,
только `-p <свой крейт>`. Полные прогоны (`--workspace`, весь Playwright) не запускать: их согласует координатор с владельцем. Проверять частями, до минуты.
**Данные.** Общий каталог — `/mnt/d/projects-data/jafari-maps/moon/{sources,out}`; качать можно только ступень `small`. Стенд 9270 и его данные не трогать; свои порты — 9281–9289 по номеру агента.

## 9. Изменения контракта

**Уточнения веба (ветка `moon/web`).** Раздел 4 не называл форму ответов; веб ждёт такую. Лишние поля не мешают, чужая форма пропускается, а не угадывается.

- `GET /api/v1/datasets`: `body` — строка, как в манифесте (`"moon"`); объект `{id, radius}` раздела 5 веб собирает сам из `/planets/{body}`. Радиус в метрах.
- Снимки объектов раздавал никакой запрос: нужен `GET /api/v1/planets/{body}/photos/{файл}`. В карточке — `photos: [{file, caption:{kk,ru,en}, credit, license, source}]`, `file` — имя внутри `photos/`.
- `measure`: `line` → `{length_m}`; `area` → `{area_m2, perimeter_m}`; `profile` → `{length_m, profile:{distance:[м], height:[м|null], ascent, descent, min, max}}` (как `elevation` у маршрута);
  `crater` принимает две точки, центр и край вала, → `{diameter_m, rim_m, floor_m, depth_m, uncertainty_m, method:{kk,ru,en}}`, неизвестное — `null`.
- `objects/{id}`: `{id, class, names, position, facts:{<имя>:{value, unit, source, confidence}}, photos, missions:[{id, names}]}`. Имена фактов: `diameter_m, area_m2, height_m, depth_m, rim_m, floor_m, age, geology, iron_feo, titanium_ti (`wt%`, с `over`: `disc` — среднее по кругу, `centre` — в центре, и `footprint_m`, сколько видит прибор),
  iau_type, iau_id, origin, approved, quad`. `value` — число, строка или `{kk,ru,en}`; `source` — как в `layers.json`. `id` — тот же, что у поиска и тайлов.
- `missions` и `ephemeris`: форма ветки `moon/science` (`crates/planet/src/{missions,ephemeris}*`): `sites`, `tracks[].lines`, `missing_tracks`, `labels`, `sources`; столбцы `sun_lon…earth_km`, аппараты `orbits[].{x_km,y_km,z_km}`.
  Между строками — кубический многочлен Лагранжа, крайние строки только для него. После `tracked_until` веб говорит, что это прогноз.
- `setSunVector(null)` и `setBodyInSky(null)` убирают Солнце и Землю.

**Обработка (агент 3)**, формата не меняет:

- `*.values.jgf`: «хранимое» — это высота, которую возвращает `HeightTile` (в «метрах» формата), а не число шагов: истинное = `sample × scale + offset`. `scale` и `offset` есть и в `META` файла. У слоя с классами
  `scale` = 1, `offset` = 0, число — код класса, брать ближайший отсчёт, не интерполировать.
- `META` файлов рельефа и чисел: `body`, `frame`, `max_zoom`, `bbox`. `bbox` — квадрат карты в градусах **рамки**, `[-180,-85.05,180,85.05]`; у полярных файлов глубже z4 есть только тайлы, где истинная |широта| ≥ 60°.
- Слой описывает `planet::build::Layer` (`info` = строка `layers.json`, источники `warp::Sources`, краски `Paint`, `range`, `values`); пишет `Builder::layer`. Слои даёт `planet::science`, файлы пишет `planet::build`.
- Сборка целиком — `planet::build::recipe::build(&Options, Science, told)`. Наука отдаёт `planet::science::collect(&Shelf, &Body) -> Result<Science>`: `layers` (слои), `texts` (файлы вроде `objects.json`), `sources` (id и версия записей реестра для них).
  `missions.json` и `ephemeris.json` рецепт пишет сам из `missions::build` и `ephemeris::build`.
- Имена kk/ru — только из Wikidata (CC0) по номеру справочника МАС (P2824); нет подписи — остаётся латинское имя МАС. Вектор — до z12.

**Уточнения сервера и пакетов (ветка `moon/offline`).** Формы ответов — как их записал веб (ветка `moon/web`); ниже то, чего там нет.

- **Имена файлов набора плоские.** Манифест, пакет и сервер принимают только буквы, цифры и `. _ -`: косая черта — выход за каталог. Поэтому снимков в `photos/…` нет:
  файл называется `photo-<имя>` (`photo-tycho-m119929852.webp`) и записан в манифест, в `objects.json` — `"file": "tycho-m119929852.webp"`, раздаёт `GET /api/v1/planets/{body}/photos/{имя}`. WebP, JPEG или PNG, до 16 МБ.
- **Манифест:** `geobuild::manifest::Manifest.body: Option<String>`, у Луны `Some("moon")`. У набора другого тела не бывает `graph.jgf`, `territory.json`, `countries.json`, имён `world` и `world-base`.
  Пакету с другим телом нужна программа 1.0.0: прежние приняли бы Луну за Землю.
- **`objects.json`** — массив `[{ "id": "<id объекта в features.jgf>", … }]`, форма записи — ответ `objects/{id}`. Записи нет — сервер отвечает тем, что есть в `features.jgf`.
- **META у полярных и `values` файлов** — та же `{max_zoom, bbox}`, `bbox` — в координатах рамки. На наибольшем масштабе отсутствие тайла значит «нет данных», высоту тогда даёт другая рамка.
- **Слой**: рамка в `layers.json` без файла `<слой>-<рамка>.pmtiles` — ошибка набора. `values` требует `<слой>-<рамка>.values.jgf` хотя бы для одной рамки слоя.
- **Точка → рамка** для чисел и высот: та, где у точки мельче шаг сетки; нет данных — следующая.

**Ядро (агент 1).**

- **Масштаб.** `zoom` камеры у тела — масштаб на местности: м/пиксель в центре = окружность / (512 · 2^zoom) на любой широте и в любой рамке. У Земли, как прежде, это масштаб Меркатора.
- **Шар на всех масштабах.** Глобус тела — точная сфера и вблизи, в плоскость не переходит. Плоская карта (`mercator`) сворачивается в шар ближе широт 60–70° и на масштабах 6,5–8;
  в полярной рамке карта — всегда шар.
- **Смена рамки** ждёт тайлов новой рамки: 75° / 70°, но не дальше 80° / 64°, там она происходит и без них.
- **Шапки** на глобусе `main` — тайлы одной полярной рамки, ближней к центру. Они плоские. Подписи и выбор объектов внутри шапки берутся из тех же тайлов: лишних загрузок и проходов нет.
- **`frames`** у набора и у `terrain` — массив имён (`["main","north","south"]`), у слоя `layers.json` — объект с масштабами.
- **Глубина у каждой рамки своя.** У рельефа — `terrain.max_zooms` (`{"main":5,"north":8,"south":8}`); рамка, которой там нет, берёт `terrain.max_zoom` (это глубина `main`). У слоёв-картинок —
  `frames.<рамка>.max_zoom`. Одинакова только глубина векторных тайлов: `max_zoom` набора. Смена рамки ждёт тайлов новой рамки на её собственной глубине.
- **Атрибуты имён**: `diameter_m`; первый масштаб имени — `Body::name_zoom`, его кладёт сборка атрибутом `min_zoom`.
- **Спутниковые кратеры** (`iau=SF`, «Newton G») помечаются в тайле `minor = 1` (`geobuild::tiles` из `kind`). Имя такого кратера видно, когда сам
  он не меньше 96 px (именованный — 24 px) или масштаб подробнее 15 м/px, и место ему достаётся после всех именованных. В наборах, собранных раньше,
  пометки нет: там спутниковые ведут себя как именованные, тайлы надо пересобрать.
- **Точки приложения с названиями** — `setOverlay({ type: 'points', labels })`: подписи карты их обходят.
- **Тематические слои** (тепло, потоки, шестиугольники, ветер, события) остаются земными: верны только в рамке `main`. Линии, области и точки `setOverlay` верны в любой.
- `render/raised.rs` тронут ядром: отбор тайлов и взгляд «сверху» для шара. Дальше файл ведёт агент 4.
- **3D Tiles:** набор — один ZIP `models-<id>.zip` с `tileset.json` в корне; id перечислены в `models` ответа `GET /planets/{body}`, файлы — `GET /planets/{body}/models/{id}/{версия}/{файл}`.
- **Числа `values`** хранятся как высоты, поэтому хранимое число лежит в пределах ±12 000: `scale` и `offset` подбираются под это.
- **`/reverse`** у другого тела пуст: он ищет населённые пункты и дома. Объект под точкой берётся из тайлов.
