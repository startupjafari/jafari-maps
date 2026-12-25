# Рельеф: контракты

Документ обязателен для всех, кто работает с рельефом. Менять контракт можно только вместе со всеми, кто им пользуется.

## Источник

Copernicus DEM GLO-30 Public (AWS Open Data, `copernicus-dem-30m`): Cloud Optimized GeoTIFF, 1° × 1°, float32, DEFLATE,
предсказатель 3, блоки 1024 × 1024, шаг около 30 м. Высоты — над геоидом EGM2008. Это модель **поверхности** (DSM): в
неё входят дома и лес, поэтому в городе и в лесу высота выше земли. Интерфейс обязан говорить об этом честно.

Казахстан с запасом 0,2° — 436 файлов, 15,20 ГБ, покрытие полное (23.12.2026). Загрузка — **только после подтверждения
владельца**; до него — не больше двух файлов (~70 МБ): `N43_E076`, `N43_E077` (Алматы и Заилийский Алатау).

**Лицензия** (Licence for the use of the Copernicus WorldDEM-30, статьи 4–7): бесплатно, без срока, разрешены копирование,
распространение, переработка и сочетание с другими данными; коммерческое использование не ограничено. Обязательно:

- подпись: `produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018
  provided under COPERNICUS by the European Union and ESA; all rights reserved`;
- предупреждение: `The organisations in charge of the Copernicus programme by law or by delegation do not incur any liability
  for any use of the Copernicus WorldDEM-30`;
- не создавать впечатления, что проект одобрен этими организациями.

На карте — короткая ссылка `Copernicus DEM © DLR, Airbus`, ведущая к полному тексту в «О карте»; полный текст — ещё в `NOTICE`.

### Весь мир: ETOPO 2022

Рельеф мировой основы — ETOPO 2022 v1, 60 угловых секунд, «surface» (NOAA NCEI, <https://doi.org/10.25921/fd45-gt74>, CC0 1.0): один GeoTIFF 21600 × 10800, float32, EGM2008,
465 969 062 байта (25.12.2026),
<https://www.ngdc.noaa.gov/mgg/global/relief/ETOPO2022/data/60s/60s_surface_elev_gtif/ETOPO_2022_v1_60s_N90W180_surface.tif>.

```sh
jmaps fetch planet --terrain                                        # скачать, или
jmaps import planet --source etopo --version 2022.1 <файл.tif>      # взять принесённый
jmaps base --terrain                                                # основа с terrain.jgf, масштабы 0–7
```

- В файле есть и дно. Под океаном из основы высота становится 0 м, под Каспием — −28 м: рисуется поверхность воды, а не дно. Суша ниже моря (Прикаспий, Мёртвое море) остаётся своей.
- Сервер отдаёт эти высоты в составном `world` до z7: где у страны нет подробного рельефа и в дырах на стыке. `POST /elevation` их **не использует**: точка вне подробного рельефа —
  `null`, а не высота с шагом 1,8 км.

### Шаг высот

`jmaps build <регион> --only terrain --terrain-zoom 12` пишет высоты с полной подробностью источника: 25 м между точками в середине Казахстана вместо 50 м при обычных 11. Исходники держать на диске Linux: через
`/mnt/d` в WSL чтение идёт мелкими кусками и сборка почти стоит.

### Готовый рельеф — к другому набору

```sh
jmaps terrain kazakhstan --as 261214-terrain                        # взять из другой версии того же региона, или
jmaps terrain kazakhstan --from <каталог набора> --as 261214-terrain
jmaps use kazakhstan 261214-terrain
```

Карта, поиск и граф не пересобираются, версии делят файлы. Сумма взятого файла сверяется с его манифестом, рельеф другого региона не принимается. Маршруты начинают учитывать
высоты только после `jmaps build kazakhstan --only routing`. Без `--as` рельеф добавляется в саму версию.

## Файл `terrain.jgf`

Вид `RAST`, формат — `docs/GEOFORMAT.md`, чтение и запись — `geoformat::raster`. Лежит рядом с `tiles.jgf`, внесён в `files`
манифеста; источник (`copernicus-dem` или `etopo`) — в `sources`. Масштабы 0…`max_zoom`; `META` содержит `max_zoom` и `bbox`. Тайлы есть
только там, где есть данные. Точную высоту дают только тайлы `max_zoom`: грубые усреднены и выступают за край данных,
они для рисования. Высота вне данных — «неизвестно», никогда не 0.

## Сборка (Rust)

```rust
// geobuild::terrain
pub fn build(dir: &Path /* каталог с .tif */, out: &Path, opts: &TerrainOptions, progress: &(dyn Fn(&str, f32) + Sync)) -> anyhow::Result<Stats>;
// routing: высоты необязательны; без них граф строится как раньше
pub fn build(pbf: &Path, terrain: Option<&Path>, out: &Path, meta: &str, progress: …) -> anyhow::Result<Stats>;
```

`jmaps fetch <регион> --terrain`, `jmaps build <регион> --only terrain`. Порядок частей: рельеф раньше маршрутов.

## HTTP

| Запрос | Ответ |
|---|---|
| `GET /api/v1/terrain/{dataset}/{version}/{z}/{x}/{y}` | блоб (`application/x-jafari-terrain`), как у тайлов: неизменяемый кэш, `ETag`, 204 — нет данных |
| `POST /api/v1/elevation` `{"points": [[lon,lat], …]}` (1…512) `&dataset=` | `{"heights": [812.4, null]}` — метры, `null` — неизвестно, в том числе там, где есть только грубый рельеф мира |

`GET /api/v1/datasets`: возможность `"terrain"` и поле `"terrain": {"max_zoom": 11, "bbox": [w,s,e,n]}` (или `null`).

`POST /api/v1/route`: у каждого маршрута поле `elevation` (или `null`, если рельефа нет). Считает сервер, не `routing`:

```jsonc
"elevation": { "distance": [0, 61.5, …], "height": [812.4, null, …] /* 2…200 точек, одинаковой длины */,
               "ascent": 340, "descent": 120, "min": 780, "max": 1130 }
// и рядом, у маршрута: "relief": true — уклоны учтены во времени (граф построен с рельефом)
```

Набор и спуск считаются по сглаженному профилю: шум модели не должен складываться в сотни лишних метров. На мостах и в
тоннелях высота берётся по прямой между концами, а не с поверхности.

## Движок и SDK

```ts
interface Relief { shading: boolean; contours: boolean; surface: boolean }   // surface — объёмные горы при наклоне
interface JafariMap { …; setRelief(r: Partial<Relief>): void; relief(): Relief;
                      elevation(p: LngLat): number | null; }                 // по загруженным тайлам
interface DatasetInfo { …; terrain: { max_zoom: number; bbox: Bounds } | null }
```

- По умолчанию всё выключено; без `dataset.terrain` вызовы ничего не делают. Тайлы рельефа запрашиваются, только когда
  нужны, тем же загрузчиком и в том же worker.
- Затенение ложится на сушу под дорогами, зданиями и подписями, в обеих темах и на глобусе; на краю данных сходит на нет.
- Горизонтали строит worker (marching squares), шаг зависит от масштаба; каждая пятая жирнее и подписана.
- Объём (`surface`): все слои карты лежат на поверхности; подписи, метки, `project`, `unproject` и выбор объектов учитывают
  высоту. Выключено — картинка побитово такая же, как раньше.

## Маршруты

Пешком — функция Тоблера, на велосипеде — своя модель с источником в документации; автомобиль уклон не учитывает. Без
`terrain.jgf` время прежнее. Интерфейс говорит, учтён ли рельеф.
