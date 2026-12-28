# Этап «Открытые данные и живая карта» (0.3.0)

Контракты между параллельными модулями. Дополняет [ARCHITECTURE.md](ARCHITECTURE.md) и [P0_PLATFORM.md](P0_PLATFORM.md): их принципы
действуют, прежние наборы, пакеты и API остаются рабочими.

## 1. Из чего состоит

```
                      ┌──────────── crates/dataengine ────────────┐
внешний источник ───► │ net → formats → mapping → quality → store │ ◄─── пакет .jmp вида layers
                      └───────▲───────────────────────────▲───────┘
                     maps-server (админка, карта)    datahub (отдельная программа, готовит пакеты)
features.jgf (карта) ──► maps-server/catalog ──► каталог слоёв ──► Web, SDK
```

- **Слой карты** (`origin: "map"`) — уже загруженные объекты `features.jgf`, отобранные по классу и `kind`. Ничего не скачивается.
- **Слой источника** (`origin: "source"`) — объекты или картинки одного источника Data Engine.
- Источники никогда не вливаются в `features.jgf` и друг в друга: один источник — один файл базы — одна лицензия.
- **Запросы наружу не содержат ничего о пользователях.** Источник опрашивается по расписанию и целиком для своей области, а не под
  экран человека. Поэтому и WMS загружается заранее небольшой пирамидой, а не проксируется по тайлу.

## 2. Описание источника

TOML, один файл — один источник. Встроенные — `crates/dataengine/sources/*.toml` (вшиваются в программу), свои — создаёт администратор
(те же поля в JSON). Новый источник не требует правки кода, пока хватает готовых форматов. Типы — `crates/dataengine/src/definition.rs`.

Состояние проверки `readiness`: `ready` — работает; `needs_key` — нужен ключ, который вводит администратор; `needs_agreement` — нужен договор или
разрешение, включить нельзя; `unavailable` — нет открытых данных или документированного API. Последние два вида — только запись в
[SOURCES.md](SOURCES.md) и строка в каталоге с объяснением, кнопок у них нет.

`license`: `store`, `redistribute`, `commercial` — `true` только если это прямо следует из условий. Без `store` источник не включается, без
`redistribute` — не экспортируется и не попадает в пакет.

`same_event {group, rank, within_seconds, within_km, within}` — у источников одной группы бывают записи об одном событии: на карте оно
показывается один раз, данные не сливаются. `page` — адрес страницы объекта с `{id}`.

## 3. Время и состояние

У каждого источника: `kind` — `observation` (наблюдение), `forecast` (прогноз), `reference` (справочные данные). У каждой версии — `observed`
(самое позднее время наблюдения), `fetched` (когда мы последний раз успешно сверились с источником). У объекта — своё `observed`.

| `status` | Когда |
|---|---|
| `current` | данные не старше `fresh_for`; неудача последней сверки видна отдельно, в `last_error` |
| `local` | данные есть, а обновляться им неоткуда: режим air-gapped, источник остановлен или данные пришли пакетом; не старше `fresh_for` |
| `stale` | данные есть, но старше `fresh_for` |
| `unavailable` | последняя сверка не удалась, данных нет или они старше `fresh_for`; данные, если есть, показываются |
| `empty` | данных нет и попыток ещё не было |

Удачная сверка без объектов — это `current` и ноль объектов, а не ошибка. Считает сервер, в одном месте. Прогноз всюду подписан как прогноз;
слова «в реальном времени» в интерфейсе нет.

## 4. Хранение

`<state>/engine/` (у `datahub` — его каталог): `engine.db` — источники, настройки, указатели действующих версий, прогоны;
`sources/<id>.db` — объекты одного источника.

- Объект хранится с интервалом версий `[from, to)`. Версия — целое, растёт на 1, когда данные изменились; неизменные — обновляется только
  `fetched`. Действующая версия — указатель в `engine.db`; переключение всех источников пакета — одна транзакция. Откат — переставить указатель.
  Новая версия после отката получает номер больше всех прежних. Хранится `keep` последних версий (10).
- Пространственный индекс — свой (кривая Гильберта из geocore) или R*Tree SQLite.
- Повторы: один `id` дважды; тот же `category`, то же имя и расстояние ≤ `dedupe_metres`. Отброшенное считается по причинам.
- Качество: координаты в допустимых пределах и в области источника, геометрия корректна, время не из будущего (> 1 ч — отказ), длины строк, число
  вершин. Резкое падение числа объектов (стало < 50 % и было ≥ 100) у `reference` — версия не включается, прогон `rejected`, решает администратор.
- Адрес без координат геокодирует наш `geosearch` через трейт `Geocoder`, который передаёт вызывающий; без уверенного совпадения — отказ, а не догадка.

## 5. Сеть (`dataengine::net`) — единственное место, откуда выходят запросы

| | online | on-premise | air-gapped |
|---|---|---|---|
| Встроенные источники без ключа | включены сразу | выключены, включает администратор | нельзя |
| Остальные источники из интернета | включает администратор | включает администратор | нельзя |
| Внутренние источники (`internal = true`) | адреса из `--internal-net` | то же | то же, единственное, что разрешено |
| Внутренний репозиторий обновлений `--updates-url` | да | да | только адрес из `--internal-net` |
| Шлюз `--gateway` (HTTP-прокси) | да | да | нет |

Адрес проверяется **после** разрешения имени и к проверенному адресу идёт соединение (защита от DNS rebinding). Частные, петлевые, link-local,
CGNAT, метаданные облаков, ULA, IPv4 внутри IPv6 — запрещены, если адрес не входит в `--internal-net` и источник не помечен `internal`.
`--internal-ca` — свой центр сертификации вдобавок к системным и только для адресов из `--internal-net`.
Перенаправления — до 3, каждое проверяется заново, ключ на другой узел не передаётся. Наружу — только `https` (внутри допускается `http`).
Пределы: размер ответа (после распаковки тоже), время, число запросов к узлу. `Retry-After` соблюдается; повторы с нарастающей паузой, только
для обрывов, 429 и 5xx. `ETag`/`Last-Modified` — условные запросы. User-Agent — `jafari-maps/<версия>`; контакт для источников, которые
его требуют, задаёт владелец сервера (`--contact`), сами ничего не подставляем.

Ключ источника хранится зашифрованным ключом сервера, наружу API его не отдаёт, в журнал и текст ошибки он не попадает.

## 6. Пакеты

Полный пакет карты `.jmp` (формат 1) не меняется, в описание добавляются **необязательные** поля; прежние пакеты читаются. Пакет слоёв — формат 2, чтобы старая
программа честно ответила `package_format`.

Дополнение карты — формат 3, разница по распакованным данным. Кадры собираются заново тем же zstd и сверяются по BLAKE3; если не вышло —
`cannot_rebuild`, нужен полный пакет или дополнение, сделанное с `--plain`.

Новые поля описания: `kind: "map" | "layers"`, `region`, `bbox`, `obtained` (когда получены данные), `packed`, `layers: [LayerRecord]`,
`changes: {added, changed, removed}`. `LayerRecord = {source, version, base: число | null, observed, fetched, objects, changes, license, attribution, url, names}`.

Содержимое пакета слоёв — файлы `<source>.jsonl` (формат 1 слоя):

```
{"schema":1,"definition":{…без ключей…},"version":7,"base":null|6,"observed":…,"fetched":…}
{"put":{…Object…}}
{"del":"id"}
{"end":{"put":120,"del":3,"digest":"…","base_digest":"…"}}
```

Без `base` — полный набор, с `base` — отличия от этой версии. База — любая хранимая версия с отпечатком
`base_digest`, а если её нет, то уже хранимый результат с отпечатком `digest`; нет ни того, ни другого — `wrong_base`. Порядок: подпись и доверие → место → распаковка в
`staging` → разбор и та же проверка качества, что у сети → новые версии рядом → одно переключение. Ошибка на любом шаге оставляет прежнее.

**Старое поверх нового.** Установка версии с `packed` раньше действующей — отказ `older`; администратор может разрешить явно
(`allow_older: true`), это отдельная запись аудита. Откат на прежнюю установленную версию — отдельная операция.

## 7. Data Hub (`crates/datahub`, программа `jmaps-hub`)

Работает отдельно от сервера, со своим каталогом и ключом подписи. `sources`, `sync [--source …] [--theme …]`,
`pack --layers … [--bbox | --region] [--base <пакет|версия>] --key`, `pack-map <регион>` (через mappackage), `publish <каталог>`, `serve`,
`run` (расписание: sync → pack → publish). Публикуемый репозиторий — обычные файлы:

```
catalog.json       {schema:1, issued, packages:[{file, kind, id, version, base, bytes, blake3, packed, region, bbox, layers, sources, platform}]}
catalog.json.sig   подпись Ed25519 тем же ключом, что у пакетов
packages/*.jmp
```

Каталог подписан, поэтому его можно раздавать любым веб-сервером. Сервер не принимает каталог, выпущенный раньше уже виденного. Загрузка — с продолжением по `Range`.

`serve` — HTTPS со своим сертификатом; открытый http — только на своём узле или с `--insecure`. Входа нет: репозиторий читает любой, у кого
есть доступ к порту.

## 8. HTTP API

Адреса ниже — после `/api/v1`. `Map` — как у карты (`public_access`), `Data` — администратор первой организации, чтение и изменение, см. P0.

| Запрос | Доступ | |
|---|---|---|
| `GET /catalog?dataset=` | Map | `Catalog` |
| `GET /catalog/objects?dataset=&layers=&bbox=&zoom=&q=` | Map | `Marks`; `layers=education:school+college,banks` — после двоеточия подкатегории; `with` — слои, запрошенные отдельно; в ответе `repeated`, `repeated_all`, в карточке `also` |
| `GET /sources/{id}/objects/{object}` | Map | карточка объекта источника |
| `GET /sources/{id}/images/{version}/{z}/{x}/{y}` | Map | PNG/JPEG растрового слоя |
| `GET /sources/{id}/objects/{object}/snapshot` | Map | кадр разрешённой камеры, кэш ≥ 10 с |
| `GET /sources` | Data | `[SourceState]`, включая недоступные, с причиной |
| `POST /sources` `{definition}` · `PATCH /sources/{id}` `{enabled?, every?, access?, definition?}` · `DELETE /sources/{id}` | Data | встроенный нельзя удалить и нельзя менять его описание |
| `PUT /sources/{id}/key` `{key}` · `DELETE` | Data | 204 |
| `POST /sources/test` `{id}` или `{definition}` | Data | `TestReport`: ответ, формат, прочитано, отброшено, первые объекты; ничего не сохраняет |
| `POST /sources/{id}/{sync\|cancel}` | Data | 202 |
| `GET /sources/{id}/runs` · `GET /sources/{id}/versions` · `POST /sources/{id}/rollback` `{version}` | Data | |
| `GET /sources/{id}/export` | Data | GeoJSON с лицензией внутри; без `redistribute` — `409 license_forbids` |
| `POST /sources/import?name=&format=&license=&attribution=` | Data | тело — файл; новый источник без адреса |
| `POST /themes` · `PATCH /themes/{id}` · `DELETE /themes/{id}` | Data | тематический слой: `{names, group, color, icon, classes[] \| source, filter, min_zoom, access}` |
| `GET /data/packages/{file}/preview` | Data | что изменится: по слоям `{installed, incoming, added, changed, removed, older}`, место |
| `POST /data/jobs` | Data | добавляются `{kind:"install", file, allow_older?, activate?}`, `{kind:"download", package}` |
| `GET /data/updates` | Data | каталог репозитория: что новее установленного; репозиторий не задан — `{configured:false}` |
| `GET /data/history` | Data | журнал установок и откатов |
| `POST /data/trust` `{key, password}` · `DELETE /data/trust/{fingerprint}` | Data, только owner | |

```jsonc
// Catalog
{ "groups": [{"id":"services","names":{…}}],
  "layers": [{ "id":"education", "group":"services", "names":{…}, "origin":"map|source", "geometry":"point|line|area|raster",
    "color":"#…", "icon":"school", "min_zoom":0, "count":12345,
    "classes":["school", …] /* для origin=map */, "categories":[{"id":"school","names":{…},"count":1, "color":null}],
    "source":{"id":"osm","name":"…","license":"…","attribution":"…","url":"…"},
    "time":{"kind":"reference","observed":"…","fetched":"…","fresh_for":86400} /* null, если неизвестно */, "status":"current",
    "raster":{"version":3,"min_zoom":3,"max_zoom":6,"bbox":[…]} /* только raster */,
    "legend":[{"color":"#…","size":null,"names":{…}}] }] }
// Marks: точка либо группа; сервер сам группирует по сетке, привязанной к карте
{ "layers": { "education": { "total": 5120 /* в окне */, "truncated": false,
    "marks": [{"at":[lon,lat],"n":1,"id":"w1","name":"…","category":"school","color":null},
              {"at":[…],"n":37,"bounds":[w,s,e,n]}],
    "shapes": [{"id":"…","type":"line|area","coordinates":[…],"category":"…","color":null}] } } }
```

Не больше 2000 отметок на слой и 12 слоёв в запросе. `id` объекта карты — как в `/features`. Слой, недоступный пользователю, неотличим от
несуществующего. Правила `access` — те же, что у пользовательских слоёв; `null` — виден всем, кому видна карта.

## 9. SDK и движок

- `PointsOverlay` получает необязательные `counts: number[]` (готовые группы сервера: круг с числом), `colors: string[]`, `icons: string[]` — по точкам.
- `setImageOverlay(id, {url(z,x,y), minZoom, maxZoom, bounds, opacity, order} | null)` — растровый слой из тайлов 256 px Меркатора; на глобусе тоже.
- `setClassOpacity(classes: string[], opacity: 0..1)` — прозрачность и скрытие классов подложки (реки, леса, парки, POI).
- `queryOverlays` возвращает и линии, и области.

## 10. Кто за что отвечает

| Агент | Каталоги |
|---|---|
| Источники | `crates/dataengine/sources`, `crates/dataengine/tests/data`, `docs/SOURCES.md`, `docs/LICENSING.md` |
| Ядро данных | `crates/dataengine/src/{lib,definition,store,sync,quality,status}*`, `docs/DATA_ENGINE.md` |
| Сеть и форматы | `crates/dataengine/src/{net,formats}*` |
| Пакеты и Hub | `crates/mappackage`, `crates/datahub`, `crates/jmaps/src/package.rs`, `docs/PACKAGES.md`, `docs/DATA_HUB.md` |
| Сервер: каталог | `crates/maps-server/src/{catalog*,api/catalog.rs}`, тесты к ним |
| Сервер: управление | остальное в `crates/maps-server`, `crates/jmaps/src/server.rs`, `docs/API.md`, `docs/SECURITY.md` |
| Движок и SDK | `crates/mapengine*`, `packages/maps-sdk`, `docs/MAP_ENGINE.md` |
| Web: карта | `apps/web/src/{features/layers,map}`, `App.tsx`, `lib/{nav,catalog}.ts`, поиск, карточки, `docs/DESIGN.md` |
| Web: управление | `apps/web/src/features/admin`, `lib/{datacenter,sources}.ts` |
| Поставка | `deploy.sh`, `deployments`, `.github`, `docs/INSTALL.md` |
| 0 Координатор | остальное, `Cargo.lock`, версии, git, `ROADMAP.md`, `CHANGELOG.md`, `README.md` |

`docs/openapi.yaml`, `crates/maps-server/src/routes.rs`, словари `apps/web/src/i18n/*.ts` — общие: только точечные правки своих строк, перед правкой
перечитать файл. В чужой файл — только правка, без которой не собирается, с пометкой в отчёте.
