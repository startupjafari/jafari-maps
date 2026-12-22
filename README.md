# Jafari Maps

Собственная картографическая платформа Jafari Technologies: свой формат карт, графический движок, поиск,
маршрутизация, сервер, SDK и веб-приложение. Работает на своём сервере, без внешних картографических сервисов.

Версия 0.1.0 — этап 1: **Казахстан**. Что сделано, что нет и известные недостатки — в [docs/ROADMAP.md](docs/ROADMAP.md).

## Возможности

- Векторная карта 2D и 3D со зданиями, глобус, светлая и тёмная темы; WebGPU, запасной путь WebGL2.
- Поиск мест, адресов, организаций и категорий на казахском, русском и английском; «что здесь» по точке.
- Маршруты на автомобиле, пешком и на велосипеде: промежуточные точки, запреты поворотов, альтернативы.
  Время считается по дорогам, **без пробок**.
- Измерения, избранное, свои слои с импортом и экспортом.
- Роли, ключи API, журнал аудита, резервные копии.

Пробок, расписаний транспорта и спутниковых снимков нет: для них нужны лицензированные источники.

## Запуск

Нужны Rust и Node из `rust-toolchain.toml` и `.nvmrc`, pnpm, Linux или WSL2.

```sh
./deploy.sh doctor        # проверить окружение
./deploy.sh data fetch    # назовёт размер; скачает с --confirm-mb <МБ>
./deploy.sh data build    # собрать карту
./deploy.sh up            # http://127.0.0.1:9200
```

Ключ для создания первого владельца сервер пишет в журнал: `./deploy.sh logs`.

В контейнере, с уже собранной картой:

```sh
docker build -f deployments/docker/Dockerfile -t jafari-maps:0.1.0 .
MAPS_DATA=$PWD/.deploy/data docker compose -f deployments/docker/compose.yml up -d
```

## Устройство

| Каталог | Что внутри |
|---|---|
| `crates/geocore`, `geoformat` | координаты, геометрия, контейнер `.jgf` |
| `crates/geosource`, `geobuild` | чтение OSM и Natural Earth, сборка тайлов |
| `crates/geosearch`, `routing` | поиск и маршруты |
| `crates/mapengine`, `mapengine-wasm` | графический движок |
| `crates/maps-server`, `jmaps` | HTTP API и командная строка |
| `packages/maps-sdk`, `packages/ui`, `apps/web` | SDK, дизайн-система, приложение |

Подробно: [архитектура](docs/ARCHITECTURE.md), [API](docs/API.md), [безопасность](docs/SECURITY.md).

## Лицензия

Код — [Apache-2.0](LICENSE). Карты собраны из данных © участников OpenStreetMap (ODbL) и Natural Earth;
подпись источника на карте обязательна, см. [docs/LICENSING.md](docs/LICENSING.md).
