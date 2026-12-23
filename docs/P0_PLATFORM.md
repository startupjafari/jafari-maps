# Этап «Платформа»: GeoFusion, Data Center, автономность

Контракты между параллельными модулями. Дополняет [ARCHITECTURE.md](ARCHITECTURE.md): его принципы действуют, прежние форматы
и API остаются совместимыми. Старые наборы данных (без новых файлов) обязаны открываться.

**Стек не меняется.** ТЗ предлагает *рассмотреть* MapLibre, OSRM, Valhalla, OpenSearch, PostGIS, GDAL и одновременно запрещает
переписывать работающий стек без нужды. Свои движок, поиск и маршруты работают, поэтому их не заменяем.

## 1. GeoFusion (`crates/geofusion`)

`build_features` (OSM) → **слияние** → `features.jgf`. Дальше по цепочке (тайлы, поиск, сервер) ничего не меняется.

- Нормализованный источник — обычный файл объектов: `<data>/cache/<источник>/<регион>/<версия>.jgf`. Не изменился источник —
  берётся готовый (инкрементальность). Там же OSM: `cache/osm/<регион>/<версия>.jgf`.
- Новый объект: `SourceKind::Other`, в `id` старшие 4 бита из 62 — номер источника (`Source::namespace`, 0 — Natural Earth),
  ниже — 58 бит BLAKE3 от исходного идентификатора. Совпадение `id` — ошибка сборки, а не потеря объекта.
- Происхождение в атрибутах: `source` (id реестра), `source:id` (исходный), `source:confidence` (0–1, только если дал источник
  или посчитан нами — тогда правило в документации). У объекта OSM атрибутов `source*` нет. Дополненное поле помечается:
  `source:phone=overture`. Поля OSM **никогда не перезаписываются**, только дополняются пустые.
- `fusion.json` в наборе: по источникам и видам — прочитано, отброшено (причина), совпало, дополнено, добавлено; версии, лицензии,
  приоритеты. Файл есть в `manifest.json`.
- **Лицензии.** В реестре — `mergeable: bool`: можно ли источник влить в базу под ODbL. Нельзя (GeoNames, CC BY 4.0) — источник идёт
  независимым слоем: `extra-<источник>.jgf` (объекты) и `search-<источник>.jgf` (индекс), в `features.jgf` его данных нет ни в каком виде.
- `jmaps build <регион> --as <версия>` — собрать под другим именем версии, не трогая прежние. Откат — `jmaps use`.
- `jmaps diff <регион> <a> <b>` — добавлено, удалено, изменено.

```rust
pub fn fuse(osm: &Path, extras: &[Input], out: &Path, meta: &str, progress: Progress) -> anyhow::Result<Report>;
```

## 2. Поиск по нескольким индексам

`geosearch::Federated::new(Vec<(String /* источник, "" — основной */, SearchIndex)>)` с теми же `search` и `reverse`: дубликаты (то же место в
основном индексе) отбрасываются. `Hit` получает `source: Option<String>` (нет в JSON, если основной).
Сервер открывает `search.jgf` и все `search-*.jgf`; карточка объекта ищется в `features.jgf`, затем в `extra-*.jgf`.

## 3. Маршруты

- Профиль `truck`. В `RouteRequest` — необязательное `vehicle`: `{height, width, length: м, weight, axle_load: т, hazmat: bool}`,
  только для `truck`; иначе ошибка `bad_vehicle`. Без `vehicle` — типовой грузовик, значения в `docs/ROUTING.md`.
- `Router::profiles() -> Vec<Profile>`: что есть в файле. Нет профиля — ошибка `no_profile`. Старые графы без `truck` открываются.
- `Router::route_with(&RouteRequest, &Cancel)`: расчёт прерывается (`Cancel` — флаг и срок). Ошибка — `timeout`.
- `GET /datasets` дополняется полем `profiles: ["car", …]`.

## 4. Пакет карты `.jmp` (`crates/mappackage`)

Один файл: заголовок с описанием (JSON) → подпись Ed25519 описания → блоки данных. Описание содержит манифест набора, список файлов
с BLAKE3, список блоков, базовую версию (для дополнения), минимальную версию платформы. Подпись проверяется **до** записи чего бы то
ни было на диск, каждый блок — до использования. Подпись — `ring` (уже в зависимостях).

```rust
pub struct PackOptions { pub files: Option<Vec<String>>, pub base: Option<PathBuf> /* каталог набора: пакет-дополнение */ }
pub fn create(dataset: &Path, out: &Path, key: &SigningKey, o: &PackOptions, c: &dyn Control) -> Result<PackageInfo>;
pub fn inspect(package: &Path, trust: &TrustStore) -> Result<PackageInfo>;   // trusted_by: Option<String>, needs: Option<версия>
pub fn install(package: &Path, data: &Path, trust: &TrustStore, c: &dyn Control) -> Result<Installed>; // возобновляемо; не включает версию
pub trait Control: Sync { fn progress(&self, done: u64, total: u64); fn state(&self) -> Run /* Go | Pause | Cancel */; }
```

- `Pause` оставляет готовое в `<data>/staging/<id>`, повторный `install` продолжает; `Cancel` убирает его.
- Каталог версии появляется переименованием, после сверки всех файлов. Место на диске проверяется заранее.
- Неизвестный ключ — отказ `Untrusted`. Обхода проверки нет. Ключи доверия — `<state>/trust/*.pub` (одна строка: имя и base64).
- CLI: `jmaps package keygen|trust|create|inspect|install`.

## 5. Режимы работы

`--mode online|on-premise|air-gapped` (`JMAPS_MODE`), по умолчанию `on-premise`. Код один.

| | online | on-premise | air-gapped |
|---|---|---|---|
| Сервер обращается наружу | нет (с 0.3.0 — [Data Engine](P1_OPEN_DATA.md)) | нет (то же) | нет |
| `jmaps fetch` | да | да | отказ до открытия соединения |
| LDAP | любой адрес | любой адрес | только частные адреса |

## 6. HTTP API: дополнения

`GET /auth/status` получает `mode`, `ldap: bool`.

**Второй фактор (TOTP, RFC 6238).** `POST /auth/login` принимает `totp` (код или запасной код). Нужен, но не передан — `401 totp_required`;
неверный — `401 totp_invalid` (у уже вошедшего — `400`). `POST /auth/totp/begin {password}` → `{secret, uri}`; `POST /auth/totp/confirm {code}` → `{recovery_codes: [10]}`;
`POST /auth/totp/disable {password, code}` → 204. `GET /auth/me` и список пользователей получают `totp: bool`, `origin: "local"|"ldap"`.
`PATCH /users/{id} {totp: false}` — сброс администратором, но не себе (`403`). Свой пароль
меняется только через `/auth/password`, в `PATCH` — `409 use_password_change`. Повтор использованного кода отклоняется.

**LDAP / Active Directory.** Файл `--ldap-config` (TOML или JSON): адрес, STARTTLS/LDAPS, свой CA, учётная запись поиска, база, фильтр, группы →
роли. Пароль локально не хранится. Без TLS — отказ, кроме явного `insecure = true`. Локальные записи работают и без LDAP.
Имя, роль и пароль таких людей ведёт каталог: `409 managed_by_directory`. Каталог недоступен — при входе обычный `401 invalid_credentials`, при
подтверждении своего пароля — `503 directory_unavailable`.

**Доступ к слоям.** У слоя `access: {role: "viewer"|"editor"|"admin", users: [id] | null}`; по умолчанию `{viewer, null}`. Недоступный слой
неотличим от несуществующего. Меняется через `PATCH /layers/{id} {access}` или вместе с содержимым (`POST`, `PUT`; `PUT` без `access` его не
трогает). Владелец видит все слои; ключ API — редактор при `layers:write`, иначе наблюдатель, и слоёв со списком людей не видит.

**Data Center.** Только admin **первой** организации сервера (наборы общие для всех) и при `--manage-data`; иначе `403 data_locked`.
`GET /data/status` ему доступен и без ключа, с `manageable: false`.

| Запрос | |
|---|---|
| `GET /data/status` | `{mode, manageable, disk: {total, free}, datasets: [{id, version, names, current, bytes, created, files: [{name, bytes}], sources: [{id, version, license, attribution, url}]}], trusted_keys: [{name, fingerprint}]}` |
| `GET /data/packages` | файлы `<data>/packages/*.jmp`: `[{file, bytes, info: PackageInfo \| null, error: код \| null}]` |
| `DELETE /data/packages/{file}` | 204 |
| `POST /data/uploads` `{file, bytes}` | `201 {id, file, bytes, offset}`; `GET` — список; `DELETE /data/uploads/{id}` |
| `PUT /data/uploads/{id}?offset=` | тело — кусок до 8 МиБ → `{offset}`; неверный `offset` — `409 wrong_offset` с действительным; последний кусок публикует файл |
| `POST /data/jobs` | `{kind: "install", file}` · `{kind: "verify", dataset, version}` · `{kind: "export", dataset, version, files?, base?}` → `202 Job` |
| `GET /data/jobs`, `POST /data/jobs/{id}/{pause\|resume\|cancel}` | `Job = {id, kind, target, state: "queued"\|"running"\|"paused"\|"done"\|"failed"\|"cancelled", done, total, error, created}` |
| `POST /data/datasets/{id}/{version}/activate` | 204; повреждённая — `409 dataset_rejected`, прежняя остаётся |
| `DELETE /data/datasets/{id}/{version}` | 204; действующую — `409 dataset_active` |

Одновременно идёт одно задание. После перезапуска все незаконченные — `paused`; установка продолжается, проверка и экспорт
начинаются заново. Ещё отказы: `409 in_use`, `job_state`, `file_exists`; `507 no_space`. Всё это попадает в аудит.
Экспорт подписывается ключом сервера `<state>/package.key`; нет ключа — `409 no_signing_key`.

## 7. Кто за что отвечает

| Агент | Каталоги |
|---|---|
| 1 GeoFusion | `crates/geofusion`, `crates/geosource`, `crates/jmaps/src/data.rs`, `docs/DATASETS.md`, `docs/LICENSING.md`, `docs/GEOFUSION.md` |
| 2 Движок и SDK | `crates/mapengine*`, `packages/maps-sdk`, `crates/geobuild/src/tiles.rs`, `docs/MAP_ENGINE.md` |
| 3 Поиск | `crates/geosearch`, `docs/SEARCH.md` |
| 4 Маршруты | `crates/routing`, `docs/ROUTING.md` |
| 5 Web | `apps/web`, `packages/ui`, `docs/DESIGN.md` |
| 6 Сервер | `crates/maps-server`, `crates/jmaps/src/server.rs`, `docs/API.md`, `docs/openapi.yaml`, `docs/SECURITY.md` |
| 7 Пакеты и поставка | `crates/mappackage`, `crates/jmaps/src/{main,package}.rs`, `deploy.sh`, `deployments`, `.github`, `docs/INSTALL.md` |
| 0 Координатор | остальное, `Cargo.lock`, git |

В чужой файл — только точечная правка, без которой не собирается, и с пометкой в отчёте.
