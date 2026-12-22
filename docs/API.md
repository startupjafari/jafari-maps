# HTTP API Jafari Maps Server, версия 1

Машиночитаемое описание — [`openapi.yaml`](openapi.yaml); тест `openapi_matches_router` следит, чтобы список маршрутов
в нём совпадал с сервером. Здесь — правила, которых в схеме не видно.

## Общее

- Координаты — `[долгота, широта]` в градусах, расстояния — метры, длительности — секунды, время — RFC 3339 (UTC).
- `lang` — `kk`, `ru` или `en`; без параметра — `ru`.
- Ошибка всегда имеет вид `{"error":{"code":"no_route","message":"…"}}`. Ветвитесь по `code`; `message` — по-английски,
  для разработчика, показывать его пользователю не нужно (исключение — ошибки построения маршрута: они на языке `lang`
  из запроса). Введённые координаты и текст в `message` не повторяются.
- `X-Request-Id` в ответе связывает запрос с записью в журнале сервера.
- Ответы API, кроме тайлов, — `Cache-Control: no-store`.

| Код HTTP | `code` |
|---|---|
| 400 | `bad_request`, `bad_bearing`, `invalid_password`, `invalid_layer` |
| 401 | `unauthorized`, `invalid_credentials`, `invalid_setup_token` |
| 403 | `forbidden`, `csrf`, `origin_not_allowed`, `scope_missing` |
| 404 | `not_found`, `unknown_dataset`, `unknown_version`, `no_search_data`, `no_routing_data`, `outside_coverage`, `point_too_far`, `no_route` |
| 405 | `method_not_allowed` |
| 409 | `already_configured`, `login_taken`, `last_owner`, `quota_exceeded` |
| 413 | `too_large` |
| 415 | `unsupported_media_type` |
| 429 | `rate_limited` (есть `Retry-After`) |
| 500 | `internal`, `data_corrupted` |
| 503 | `overloaded`, `timeout`, `preparing`, `not_ready` (есть `Retry-After`) |

## Вход

Браузер входит по cookie `HttpOnly; SameSite=Strict`, скриптам она недоступна. Любой изменяющий запрос с cookie обязан
прийти со своего же источника (`Origin`), иначе — `403 csrf`; браузер ставит заголовок сам. Интеграции передают
`Authorization: Bearer jmk_…`.

```jsonc
GET  /api/v1/auth/status    → { "setup_required": false, "public_access": true, "version": "0.1.0" }   // без входа
POST /api/v1/auth/setup     { "token": "…из консоли сервера…", "organization": "Моя компания",
                              "login": "owner", "name": "Имя", "password": "не короче 12 знаков" } → 201 Me
POST /api/v1/auth/login     { "login": "owner", "password": "…" } → Me
GET  /api/v1/auth/me        → Me; без входа — 401
POST /api/v1/auth/password  { "current": "…", "new": "…" } → 204; остальные сессии закрываются; wrong_password — неверен текущий, invalid_password — слаб новый
POST /api/v1/auth/logout    → 204
// Me
{ "user": { "id": "…", "login": "owner", "name": "Имя", "role": "owner" }, "organization": { "id": "…", "name": "…" } }
```

`login` — 2–64 знака `a-z 0-9 . _ @ + -`, регистр не различается, уникален на весь сервер. Подбор замедляется по адресу
клиента (`429`), учётная запись при этом не блокируется.

## Карта, поиск, маршруты

Доступны без входа, если `public_access = true`; иначе нужны сессия или ключ с нужным `scope`.

| Запрос | `scope` ключа |
|---|---|
| `GET /api/v1/datasets` | любой |
| `GET /api/v1/tiles/{dataset}/{version}/{z}/{x}/{y}` | `tiles` |
| `GET /api/v1/search`, `/reverse`, `/features/{dataset}/{id}` | `search` |
| `POST /api/v1/route` | `routing` |

- **Наборы данных.** `capabilities` перечисляет только то, что построено и открылось: `tiles`, `search`, `routing`,
  а также `features` — готовы карточки объектов (индекс к ним сервер строит сам при первом открытии набора).
- **Тайлы.** Адрес содержит версию, поэтому ответ неизменяем (`immutable`); есть `ETag` и `304`. Пустой тайл — `204`,
  масштаб вне `min_zoom..max_zoom` — `404`. После смены версии предыдущая отдаётся до следующей смены.
- **Выбор набора.** Необязательный параметр `dataset` у `search`, `reverse` и `route` (в строке запроса) называет набор
  явно. Без него поиск начинается с наборов, в рамку которых попадает точка `lat, lon` (меньшая рамка — первой), и только
  если там пусто — идёт по остальным; без точки ответы всех наборов объединяются по `score`. Маршрут берёт набор, чья
  рамка содержит все точки; если таких нет — `outside_coverage`. Маршрут между разными наборами не строится.
- `limit` поиска — 1..50 (по умолчанию 10), `reverse` — 1..20 (по умолчанию 1); `bbox=запад,юг,восток,север`; `lat` и
  `lon` — только вместе; `q` — до 200 знаков.
- **Пробок нет**: `duration` — по разрешённым скоростям и типу дороги.

## Управление

| Запрос | Кто | Тело |
|---|---|---|
| `GET /api/v1/users` | admin | |
| `POST /api/v1/users` | admin | `{login, name, role, password}` → 201 |
| `PATCH /api/v1/users/{id}` | admin | любые из `{name, role, password, disabled}` |
| `DELETE /api/v1/users/{id}` | admin | 204 |
| `GET /api/v1/keys` | admin | |
| `POST /api/v1/keys` | admin | `{name, scopes, rate_per_min?, allowed_origins?, expires_at?}` → 201, поле `key` — единственный раз |
| `DELETE /api/v1/keys/{id}` | admin | 204 |
| `GET /api/v1/audit?before=&limit=` | admin | от новых к старым; `before` — `id` последней полученной записи |
| `GET/POST /api/v1/places`, `PATCH/DELETE /api/v1/places/{id}` | любой вошедший, только свои | `{name, position, note?, color?}` |
| `GET /api/v1/layers`, `GET /api/v1/layers/{id}` | viewer или ключ с `layers:read` | |
| `POST /api/v1/layers`, `PUT/DELETE /api/v1/layers/{id}` | editor или ключ с `layers:write` | GeoJSON |

Списки — просто массивы. Администратор управляет редакторами и наблюдателями; назначать и менять администраторов и
владельцев может только владелец. Последнего владельца нельзя удалить, понизить или отключить. Смена пароля, роли
и отключение закрывают сессии пользователя. Чужой `id` (другой организации) — всегда `404`, как несуществующий.

```jsonc
// User
{ "id": "…", "login": "aida", "name": "Аида", "role": "editor", "disabled": false,
  "created": "2026-12-22T10:00:00Z", "last_login": null }
// Key
{ "id": "…", "name": "Сайт", "prefix": "jmk_Ab12", "scopes": ["tiles", "search"], "rate_per_min": 600,
  "allowed_origins": ["https://example.kz"], "expires_at": null, "created": "…", "key": "jmk_…" /* только при создании */ }
// Place
{ "id": "…", "name": "Дом", "note": "", "position": [76.9, 43.2], "color": "blue", "created": "…" }
// Layer (в списке и в ответах POST/PUT)
{ "id": "…", "name": "Склады", "features": 12, "bytes": 3456, "created": "…", "updated": "…" }
// Audit
{ "id": 17, "time": "…", "action": "user.create", "actor": { "type": "user", "id": "…", "name": "owner" },
  "target": "…" /* или null */, "ip": "192.0.2.1" /* или null */, "details": { "role": "editor" } }
```

`actor.type` — `user`, `key`, `system` или `anonymous`.

### Ключи API

`scopes`: `tiles`, `search`, `routing`, `layers:read`, `layers:write`. `rate_per_min` — от 1 до 100 000, по умолчанию 600.
Ключ с пустым `allowed_origins` — серверный: запрос из браузера с чужого сайта получит `origin_not_allowed`. Ключ для сайта
перечисляет источники (`https://example.kz`, без пути) или `*`; запрос без `Origin` таким ключом не принимается. Это
защита от чужих сайтов, а не от программ: вне браузера `Origin` можно подделать, поэтому ставьте ключу лимит.

### Слои

Тело — GeoJSON `FeatureCollection` с обязательным полем `name` (1–120 знаков). Проверяются типы, диапазоны координат,
замкнутость колец; пределы по умолчанию — 8 МБ, 50 000 объектов, 500 000 вершин, 200 слоёв на организацию. Посторонние
поля верхнего уровня и объектов не сохраняются (`id`, `properties`, `geometry` — сохраняются). `GET /layers/{id}`
возвращает `FeatureCollection` с `name`. `Content-Type` — `application/geo+json` или `application/json`.

## Пределы частоты

У ключа — свой `rate_per_min`; у пользователя и у адреса — общий предел и отдельный, меньший, для поиска и маршрутов.
IPv6 считается по сети /64. Превышение — `429` и `Retry-After`. Тяжёлые запросы идут через ограниченную очередь:
переполнение — `503 overloaded`, слишком долгий расчёт — `503 timeout`.

## Состояние

`GET /healthz` — процесс жив. `GET /readyz` — `200`, если база доступна и наборы данных просмотрены; иначе `503`.
`GET /metrics` — Prometheus: с `Authorization: Bearer <metrics_token>`, если он задан, иначе только с самого узла напрямую.

## Замер раздачи тайлов

`cargo run --release -p maps-server --example tile_load -- .deploy/data kazakhstan 32 10` — HTTP/1.1 с keep-alive, без TLS,
случайный порядок по выборке 51 339 из 924 119 тайлов Казахстана (в среднем 325 байт), длина каждого ответа сверяется.
Сервер и нагрузка — в одном процессе на 4 ядрах i5-12400 (WSL2), файл в кэше ОС, журнал запросов выключен, на машине шли другие
задачи (load average 5–6). 22.12.2026:

| Соединений | Запросов/с | p50 | p99 | Наибольшая |
|---|---|---|---|---|
| 1 | 41 476 | 0,02 мс | 0,04 мс | 4,7 мс |
| 32 | 92 077 | 0,32 мс | 0,79 мс | 13,6 мс |
| 256 | 124 092 | 1,93 мс | 4,06 мс | 210 мс |

С другими серверами не сравнивали. С TLS, журналом и холодным диском числа будут ниже — это не измерялось.
