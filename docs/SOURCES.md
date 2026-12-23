# Источники открытых данных

Что проверено, что подключено и чего не хватает. Проверка — **23.12.2026**: единичные запросы с User-Agent `jafari-maps/0.3`,
условия — по страницам самих источников. Где страница не открылась, это сказано прямо. Юридической экспертизы не было.

Описания, по которым работает программа, — `crates/dataengine/sources/*.toml` (поля — [P1_OPEN_DATA.md](P1_OPEN_DATA.md), раздел 2).
Образцы ответов — `crates/dataengine/tests/data`. Общие правила лицензий — [LICENSING.md](LICENSING.md).

## Сводка

«Хр. / расп. / комм.» — разрешены ли хранение, распространение, коммерческое использование: «да» — прямо следует из условий,
«нет» — запрещено **или не сказано**.

| Источник | Описание | Состояние | Данные по Казахстану | Лицензия | Хр. / расп. / комм. | Ключ |
|---|---|---|---|---|---|---|
| USGS, землетрясения | `usgs-earthquakes` | работает | да, 5 событий за 30 дней в рамке | общественное достояние США | да / да / да | нет |
| ЕМСЦ, землетрясения | `emsc-earthquakes` | работает | да, 83 события за 30 дней в рамке | CC BY 4.0 | да / да / да | нет |
| NASA FIRMS, файлы | `firms-viirs` | работает | да, 47 точек за сутки | открытые данные NASA | да / да / да | нет |
| NASA FIRMS, API | `firms-viirs-area` | нужен ключ | да, до 5 дней | то же | да / да / да | бесплатный |
| METAR (NOAA/NWS) | `metar-weather` | работает | 20 аэропортов Казахстана, 48 станций в рамке | общественное достояние США | да / да / да | нет |
| Sensor.Community | `sensor-community-air` | работает | 14 датчиков PM2.5 (29 записей) | DbCL 1.0 | да / да / да | нет |
| Copernicus GloFAS | `glofas-floods` | работает | да, **прогноз** | лицензия CEMS-FLOODS | да / да / да | нет |
| NASA GIBS, снег | `gibs-snow-cover` | работает | да | открытые данные NASA | да / да / да | нет |
| NASA GIBS, снимок | `gibs-true-color` | работает | да | открытые данные NASA | да / да / да | нет |
| OpenAQ | `openaq-air` | нужен ключ | состав станций без ключа не проверить | своя у каждого поставщика | да / **нет** / **нет** | бесплатный |
| data.egov.kz, ЦОНы | `egov-service-centres` | нужен ключ | да | правила портала | да / да / **нет** | бесплатный |
| Казгидромет | `kazhydromet` | нужен договор | да | не опубликована, есть прейскурант | нет / нет / нет | — |
| map.gov.kz (НИПД) | `nsdi-geoportal` | нужно разрешение | да, 3803 набора | `not_specified` | нет / нет / нет | — |
| ru.qaj.kz | `qaj-road-conditions` | нужна договорённость | проверить не удалось | неизвестна | нет / нет / нет | — |
| kaztoll.kz, камеры | `kaztoll-cameras` | нужна договорённость | да | не опубликована | нет / нет / нет | — |
| Городские и туристические камеры | `city-cameras` | нужно разрешение владельцев | да | не опубликована | нет / нет / нет | — |
| GDACS | `gdacs-alerts` | нужно подтверждение | редко | разрешения нет | нет / нет / нет | нет |
| ashyq.data.gov.kz | `ashyq-data` | недоступен | проверить не удалось | не найдена | нет / нет / нет | — |
| stat.gov.kz | `national-statistics` | нет объектов на карте | да, таблицы | свободная, со ссылкой | да / да / да | — |
| ECMWF Open Data | `ecmwf-forecast` | формат не читаем | да | CC BY 4.0 | да / да / да | нет |
| Copernicus Data Space | `copernicus-sentinel` | нет обработки снимков | да | не проверена | нет / нет / нет | для снимков |
| GTFS городов | `public-transport-gtfs` | не найдены | нет | — | нет / нет / нет | — |
| OpenStreetMap | основа карты, не Data Engine | работает | да | ODbL 1.0 | да / да / да | нет |
| Overture Maps | GeoFusion | работает | да | по записям: ODbL, CDLA и др. | по записи | нет |
| GeoNames | GeoFusion, отдельный файл | работает | да | CC BY 4.0 | да / да / да | нет |

### Добавлены 24.12.2026

Все работают без ключа и договора, условия всех разрешают хранить, распространять и использовать коммерчески. Весь мир, если не сказано
иначе; рамку администратор сужает настройкой. «Выкл.» — встроен, но включается вручную: большой. Сколько занимает каждый — в разделе
[Объёмы](#объёмы).

| Источник | Описание | По Казахстану | Лицензия | Что нового против OSM |
|---|---|---|---|---|
| OurAirports, аэропорты | `ourairports-airports` | 215 | общественное достояние | коды ICAO/IATA, размер, высота, закрытые |
| OurAirports, ВПП | `ourairports-runways` | 31 с координатами из 38 | общественное достояние | длина, покрытие, свет |
| OurAirports, маяки | `ourairports-navaids` | 83 | общественное достояние | VOR, NDB, частоты |
| WRI, электростанции | `wri-power-plants` | 33 | CC BY 4.0 | мощность, топливо; база не обновляется с 2021 года |
| Climate TRACE | `climate-trace-industry` | 146 | CC BY 4.0 | выбросы CO₂-экв. по объектам, **оценка**, не отчётность |
| Рудники и карьеры (Maus и др.) | `global-mining-areas`, выкл. | 656 | CC BY-SA 4.0 | контуры по снимкам 2019 года |
| GEM, разломы | `gem-active-faults` | 172 в рамке | CC BY-SA 4.0 | в OSM нет |
| PB2002, границы плит | `tectonic-plate-boundaries` | нет, ближайшие южнее | ODC-By 1.0 | в OSM нет |
| GCAT, стартовые площадки и ракетные шахты | `gcat-launch-sites` | 89, с Байконуром | CC BY 4.0 | годы работы |
| ЮНЕСКО, наследие | `unesco-world-heritage` | 7 | CC BY-SA 4.0 | критерии, год, состояние |
| ЮНЕСКО, биосферные резерваты | `unesco-biosphere-reserves` | 15 | CC BY-SA 4.0 | в OSM не отмечены как резерваты |
| NOAA NCEI, землетрясения | `ncei-significant-earthquakes` | 9 | общественное достояние США | история, жертвы |
| NOAA NCEI, вулканы | `ncei-volcanoes` | нет | общественное достояние США | тип, последнее извержение |
| NOAA NCEI, цунами | `ncei-tsunamis` | нет, на Каспии вне страны — 6 | общественное достояние США | история |
| Global Dam Watch | `global-dam-watch`, выкл. | 141 | CC BY 4.0 | высота, объём, назначение |
| HydroLAKES (LakeATLAS) | `hydrolakes-kazakhstan`, выкл. | 12 439, только Казахстан | CC BY 4.0 | глубина, объём |
| Kontur, 22 км | `kontur-population-world` | да | CC BY 4.0 | население шестиугольниками |
| Kontur, 400 м | `kontur-population-kazakhstan`, выкл. | 190 663, только Казахстан | CC BY 4.0 | то же, подробно |
| RGI 7.0 | `rgi-glaciers-central-asia`, выкл. | Тянь-Шань и Джунгарский Алатау | CC BY 4.0 | контур и площадь на ~2000 год |
| NASA FIRMS, весь мир | `firms-viirs-world` | да | открытые данные NASA | один спутник (NOAA-20) раз в 3 ч |
| METAR, весь мир | `metar-world` | да | общественное достояние США | 5092 станции |
| NASA GIBS | `gibs-precipitation`, `-aerosol`, `-land-temperature`, `-vegetation`, `-soil-moisture`, `-snow-mass`, `-night-lights`, `-observed-floods`, `-sea-temperature` | да | открытые данные NASA | картинки за последние дни |
| Copernicus GWIS | `gwis-fire-danger` | да, **прогноз** | CC BY 4.0 | индекс FWI |
| JRC, поверхностная вода | `jrc-surface-water` | да | Copernicus, без ограничений | сколько времени здесь была вода, 1984–2021 |
| Hansen/UMD | `forest-loss` | да | CC BY 4.0 | потеря леса 2001–2024 |
| ESA WorldCover | `esa-worldcover` | да | CC BY 4.0 | земной покров 2021 |
| ISRIC SoilGrids | `soilgrids-carbon` | да | CC BY 4.0 | углерод в почве, **модель** |

## Что нужно от владельца

1. **Бесплатные ключи** (вводятся в админке, хранятся зашифрованными): FIRMS `MAP_KEY` — <https://firms.modaps.eosdis.nasa.gov/api/area/>;
   OpenAQ — <https://explore.openaq.org> (имя и настоящая почта, один ключ на человека, передавать другому нельзя);
   data.egov.kz — «Кабинет разработчика» после регистрации. Источники с ключом проверены только по документации.
2. **Казгидромет** — договор: станции, гидропосты, качество воздуха, предупреждения; адрес и формат выгрузки, право показа третьим лицам.
3. **НИПД (map.gov.kz)** — письменное разрешение хранить и распространять выбранные наборы и указание лицензии.
4. **КазАвтоЖол** — состояние дорог и кадры камер: адреса, частота, право показа.
5. **Владельцы городских и туристических камер** — письменное разрешение каждого.
6. **GDACS** — подтверждение права хранить и распространять.
7. Юристу: коммерческое использование data.egov.kz; OpenAQ — условия каждого поставщика, если понадобится распространение.

## Работают без ключа

### USGS — землетрясения
API: `earthquake.usgs.gov/fdsnws/event/1/query`, документирован (FDSN), GeoJSON, CSV, QuakeML. Ответ за 30 дней — 4 КБ. Запрос — раз в 15 мин.
Условия: <https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits> — «USGS-authored or produced data and
information are considered to be in the U.S. Public Domain». Страница автоматическому запросу не отдалась, цитата — по выдаче поиска, взятой из архивной копии.
Слабые события Казахстана в каталог почти не попадают: в образце все пять — от 4,1 до 4,6. Взрывы отсеяны `eventtype=earthquake`.

### ЕМСЦ — землетрясения
API: `www.seismicportal.eu/fdsnws/event/1/query?format=json`, описан на <https://www.seismicportal.eu/fdsn-wsevent.html>. 83 события, 45 КБ, магнитуда от 1,9.
Условия: <https://www.seismicportal.eu/terms.html> — «provided under the Creative Commons Attribution 4.0 International (CC BY 4.0) license,
which permits reuse, including commercial use, as long as there is attribution». Там же: копировать базу целиком без разрешения нельзя — поэтому
берётся только рамка и 30 дней. Одно событие бывает и у USGS, и у ЕМСЦ; источники не сливаются, см. ниже.
Страница события: `www.seismicportal.eu/eventdetails.html?unid=<id>`.

### Одно землетрясение у USGS и ЕМСЦ
Лицензии разные, поэтому хранятся, выгружаются и пакуются источники раздельно. Когда на карте оба слоя, у общего события одна отметка — запись USGS:
все его записи в замере проверены сейсмологом (`reviewed`). Что сообщает ЕМСЦ, карточка показывает отдельно, со своей лицензией.

Правило: время — до 10 с, эпицентры — до 100 км, магнитуда — до 1,5, и пара должна быть единственной с обеих сторон. Проверено 23.12.2026 на ответах
обоих API: 23.11–23.12.2026, рамка 20–100° в. д., 25–56° с. ш. (шире нашей: в нашей мало событий USGS), USGS — 76 событий, ЕМСЦ — 4254 без взрывов.

| | половина пар | 95 % | наибольшее | предел |
|---|---|---|---|---|
| время, с | 0,9 | 3,9 | 4,4 | 10 |
| расстояние, км | 9 | 44 | 54 | 100 |
| магнитуда | 0,0 | 0,8 | 1,1 | 1,5 |

- Пара нашлась у всех 76 событий USGS, каждая единственная. От 5 с / 60 км / 1,2 до 30 с / 100 км / 1,5 набор пар не меняется, предел взят с запасом около двух раз.
- Ложные пары: если сдвинуть время USGS (400 сдвигов от 5 минут до 33 часов), случайная пара находится у 0,007 % событий.
- Афтершоки: среди 4254 событий ЕМСЦ нет ни одной пары толчков ближе 15 с и 100 км, при 60 с их две. Ближайший спорный случай — `us6000udrm`:
  через 55 с и в 61 км был другой толчок (M 3,7); при пределе 60 с он дал бы второго претендента, при 10 с — нет.
- Обратная ошибка — две отметки у одного события — возможна, если оценки разошлись сильнее пределов или рядом был второй толчок. За этот месяц таких нет, но это один
  спокойный месяц: в первые минуты после сильного землетрясения каталоги расходятся сильнее, а толчки идут чаще. Тогда на карте останутся обе отметки.

Сами пары и соседние с ними события — `crates/dataengine/tests/data/earthquake_pairs.csv`, по ним идёт тест.

### NASA FIRMS — тепловые аномалии
Файлы: `firms.modaps.eosdis.nasa.gov/data/active_fire/*/csv/*_Russia_Asia_{24h,48h,7d}.csv`. Берутся три спутника VIIRS (формат общий), 48 часов; файл NOAA-20 —
1,2 МБ зимой, летом во много раз больше. Файл накрывает всю Азию, поэтому рамка обязательна. **Suomi NPP сейчас пуст** (только заголовок, и за 7 дней тоже); его последний
снимок в GIBS — 02.11.2026. Файл в списке оставлен. MODIS не взят: другие столбцы и уверенность числом.

Это тепловая аномалия, а не подтверждённый пожар; уверенность — `low`, `nominal`, `high`; FRP — в мегаваттах.
Условия: «unless the content is marked with a use restriction or license, data provided from a NASA led mission are licensed as Creative Commons Zero (CC0)» —
<https://www.earthdata.nasa.gov/learn/use-data/data-use-policy>. Страницы earthdata.nasa.gov ответили 403, цитата — по выдаче поиска. Из-за этого вместо `CC0-1.0`
указано `LicenseRef-NASA-open-data` и показывается просимая NASA благодарность.

API `/api/area/csv/{ключ}/{источник}/{рамка}/{дней}`: до 5 дней, 5000 обращений за 10 минут. По документации столбцы те же; с ключом не проверено.

### METAR — погода в аэропортах
API: <https://aviationweather.gov/data/api/>, схема — `/data/schema/openapi.yaml`. Не больше 100 запросов в минуту и 400 записей в ответе; ответ 20 КБ; сводки раз в 30–60 мин.
Единицы по схеме: ветер — узлы (переводим в м/с), давление — гПа, видимость — уставные мили («6+» — больше шести), температура — °C.
Условия: <https://www.weather.gov/disclaimer> — «in the public domain, unless specifically noted otherwise, and may be used without charge for any lawful purpose», нельзя выдавать за
официальный материал и намекать на одобрение. Это погода на аэродроме, не прогноз; для навигации не годится. Соседние станции в рамке показываются намеренно.

### Sensor.Community — качество воздуха
API: <https://github.com/opendata-stuttgart/meta/wiki/EN-APIs>, `filter/country=KZ` — измерения за последние 5 минут, 16 КБ. User-Agent обязателен, контакт — пожелание.
Лицензия — ссылка «DB Contents License» внизу <https://sensor.community/en/> на DbCL 1.0. DbCL покрывает содержимое; о лицензии самой базы сайт не говорит
(третьи стороны указывают ODbL). Поэтому данные лежат отдельно и ни с чем не сливаются.
Датчики любительские, не поверены; влага и мороз их искажают. Устройство шлёт несколько записей, остаются только PM2.5 и только наружные.
Цвета — по нормам ВОЗ 2021 года для **среднего за сутки**, а показание мгновенное: это шкала, а не оценка вреда.

### Copernicus GloFAS — прогноз паводков
WMS `ows.globalfloods.eu/glofas-ows/ows.py`, слой `FloodSummary1_30` («Flood summary for days 1-15»), обновление раз в сутки. Загружаются 72 тайла (масштабы 3–6).
Доступ без учётной записи: «For GloFAS WMS-T access, no credentials are needed as GloFAS is open source» —
<https://confluence.ecmwf.int/spaces/CEMS/pages/247897113>. Каталог JRC для похожих слоёв пишет «Authorisation required» (по выдаче поиска); сервис отвечает без пароля, руководствуемся его документацией.
Условия: <https://ewds.climate.copernicus.eu/licences/cems-floods> — разрешены «reproduction», «distribution», «adaptation, modification and combination with other data»;
обязательна подпись «Generated using Copernicus Emergency Management Service information [год]» — **год в описании нужно менять**.
Страница условий на самом сайте GloFAS без JavaScript пуста, прочитать её не удалось.
Легенда — по документации ECMWF и цветам настоящей картинки. 23.12.2026 в рамке Казахстана картинка пустая: зимой это нормально.
Слой наблюдаемых паводков GFM не взят: при проверке он рисовал контуры съёмки, а не воду.

### NASA GIBS — снег и снимок за вчера
Готовые тайлы WMTS `gibs.earthdata.nasa.gov/wmts/epsg3857/best/…` (24.12.2026 WMS отвечал внутренними ошибками на часть тайлов), слои
`VIIRS_NOAA20_NDSI_Snow_Cover` и `VIIRS_NOAA20_CorrectedReflectance_TrueColor`.
Берётся вчерашний день: сегодняшний заполняется по мере пролётов.
Условия: <https://nasa-gibs.github.io/gibs-api-docs/> — «NASA promotes full and open sharing of data», просят указать благодарность. Под облаками и в темноте снега «нет» —
это отсутствие данных. Цвета легенды сняты на глаз с официальной картинки легенды.

### Условия источников, добавленных 24.12.2026

- **OurAirports** — <https://ourairports.com/data/>: «All data is released to the Public Domain, and comes with no guarantee of accuracy or fitness for use». Не для навигации.
- **WRI Global Power Plant Database** — CC BY 4.0, <https://github.com/wri/global-power-plant-database#license>.
- **Climate TRACE** — <https://climatetrace.org/terms>, CC BY 4.0. Исключения в условиях (EDGAR, FAOSTAT, CEDS — итоги по странам) и сектор «Other manufacturing» не загружаются.
- **Территории рудников** — CC BY-SA 4.0, <https://doi.org/10.1594/PANGAEA.942325>.
- **GEM Global Active Faults** — CC BY-SA 4.0, <https://github.com/GEMScienceTools/gem-global-active-faults#license>.
- **PB2002** — <https://github.com/fraxen/tectonicplates#license>: «made available under the Open Data Commons Attribution License».
- **GCAT** (Дж. Макдауэлл) — CC BY 4.0, <https://planet4589.org/space/gcat/index.html>.
- **ЮНЕСКО** — CC BY-SA 4.0 указана в описании наборов [whc001](https://data.unesco.org/explore/dataset/whc001/information/) и [mab001](https://data.unesco.org/explore/dataset/mab001/information/).
- **NOAA NCEI** — <https://www.ncei.noaa.gov/privacy>: «NCEI data … are in the public domain»; в метаданных — «Access to this dataset is unrestricted».
- **Global Dam Watch** — <https://www.globaldamwatch.org/database>: «distributed under a free CC BY license».
- **HydroLAKES / LakeATLAS** — CC BY 4.0, <https://www.hydrosheds.org/hydroatlas>.
- **Kontur Population** — CC BY, <https://data.humdata.org/dataset/kontur-population-dataset>. Это модель на основе GHSL, зданий и переписей, а не перепись.
- **RGI 7.0** — <https://www.glims.org/rgi_user_guide/welcome.html>: «© RGI Consortium – CC BY 4.0». Взят регион 13 (Центральная Азия); Казахстанский Алтай — в регионе 10, его пока нет.
- **GIBS** — те же условия NASA, что у снега и снимка выше.
- **GWIS** — CC BY 4.0, <https://gwis.jrc.ec.europa.eu/about-gwis/data-license>.
- **JRC Global Surface Water** — <https://global-surface-water.appspot.com/download>: «provided free of charge, without restriction of use».
- **Hansen/UMD/Google/USGS/NASA** — CC BY 4.0, [страница загрузки](https://storage.googleapis.com/earthenginepartners-hansen/GFC-2024-v1.12/download.html).
- **ESA WorldCover** — CC BY 4.0, <https://esa-worldcover.org/en/data-access>.
- **SoilGrids** — CC BY 4.0, <https://docs.isric.org/globaldata/soilgrids/index.html>.

CC BY-SA (GEM, рудники, ЮНЕСКО): изменённые данные распространяют под той же лицензией. Они хранятся отдельными слоями и ни с чем не сливаются.

### Весь мир у прежних источников

- **USGS** — весь мир от магнитуды 2,5, рамка Казахстана — все события.
- **ЕМСЦ** — остаётся региональным: [условия](https://www.seismicportal.eu/terms.html) запрещают зеркалировать каталог целиком.
- **Sensor.Community** — весь мир раз в 30 минут, 1,9 МБ на ответ.
- **FIRMS** — `firms-viirs-world`: все три спутника давали бы около 35 МБ за раз и летом больше 500 тысяч точек, поэтому один и раз в 3 часа.
  `firms-viirs` с тремя спутниками остаётся для Казахстана; одна и та же точка на карте не двоится.
- **METAR** — API отдаёт не больше 400 записей, поэтому мир — из [файла-кэша](https://aviationweather.gov/data/api/) `metar-world`. Название станции там — только код ICAO.
- **GIBS, GloFAS** — весь мир до масштаба 4, Казахстан — до 6–7.

## Объёмы

Замер 24.12.2026: каждый источник запрошен один раз, `cargo run -p dataengine --example live -- <каталог> [id…]`. Программа собрана с `opt-level = 2`, на машине шли
другие сборки, поэтому время — оценка сверху; у тайлов оно почти целиком состоит из паузы между запросами. МБ — миллионы байт; «передано» — по сети, со сжатием.

| Источник | Объектов | Передано, МБ | На диске, МБ | Время, с | Обновление |
|---|---|---|---|---|---|
| `climate-trace-industry` | 25 056 | 1,6 | 12,9 | 17,6 | 30 сут |
| `emsc-earthquakes` | 82 | <0,1 | <0,1 | 0,9 | 15 мин |
| `esa-worldcover` | 565 тайлов | 6,1 | 6,6 | 118,9 | 90 сут |
| `firms-viirs` | 116 | 2,6 | <0,1 | 7,9 | 1 ч |
| `firms-viirs-world` | 92 843 | 7,6 | 43,8 | 12,6 | 3 ч |
| `forest-loss` | 565 тайлов | 5,9 | 6,3 | 191,8 | 90 сут |
| `gcat-launch-sites` | 2 453 | 0,4 | 1,3 | 4,4 | 30 сут |
| `gem-active-faults` | 13 677 | 2,5 | 10,6 | 4,4 | 90 сут |
| `gibs-aerosol` | 405 тайлов | 6,2 | 6,6 | 191,5 | 24 ч |
| `gibs-land-temperature` | 397 тайлов | 4,2 | 4,6 | 195,2 | 24 ч |
| `gibs-night-lights` | 401 тайл | 3,0 | 3,4 | 185,9 | 24 ч |
| `gibs-observed-floods` | 405 тайлов | 1,4 | 1,7 | 160,7 | 24 ч |
| `gibs-precipitation` | 405 тайлов | 1,9 | 2,3 | 189,7 | 24 ч |
| `gibs-sea-temperature` | 397 тайлов | 3,5 | 3,9 | 183,5 | 24 ч |
| `gibs-snow-cover` | 401 тайл | 4,0 | 4,3 | 174,5 | 12 ч |
| `gibs-snow-mass` | 405 тайлов | 1,5 | 1,8 | 155,1 | 24 ч |
| `gibs-soil-moisture` | 405 тайлов | 2,6 | 2,9 | 152,2 | 24 ч |
| `gibs-true-color` | 565 тайлов | 5,5 | 6,0 | 242,3 | 12 ч |
| `gibs-vegetation` | 401 тайл | 4,0 | 4,3 | 152,1 | 24 ч |
| `global-dam-watch` | 41 145 | 69,7 | 17,2 | 11,6 | 90 сут |
| `global-mining-areas` | 44 929 | 24,7 | 43,3 | 5,2 | 90 сут |
| `glofas-floods` | 405 тайлов | 0,1 | 0,2 | 126,3 | 12 ч |
| `gwis-fire-danger` | 405 тайлов | 0,7 | 1,0 | 158,2 | 24 ч |
| `hydrolakes-kazakhstan` | 12 439 | 31,4 | 5,5 | 14,5 | 90 сут |
| `jrc-surface-water` | 441 тайлов | 2,2 | 2,6 | 194,2 | 90 сут |
| `kontur-population-kazakhstan` | 190 663 | 16,1 | 101,4 | 9,9 | 90 сут |
| `kontur-population-world` | 70 877 | 6,7 | 38,5 | 6,0 | 90 сут |
| `metar-weather` | 41 | <0,1 | <0,1 | 1,7 | 30 мин |
| `metar-world` | 5 142 | 0,4 | 3,1 | 0,7 | 30 мин |
| `ncei-significant-earthquakes` | 6 637 | 0,4 | 3,0 | 35,1 | 30 сут |
| `ncei-tsunamis` | 2 560 | 0,2 | 1,0 | 19,6 | 30 сут |
| `ncei-volcanoes` | 1 612 | 0,1 | 0,7 | 8,5 | 90 сут |
| `ourairports-airports` | 86 597 | 3,9 | 41,3 | 3,0 | 7 сут |
| `ourairports-navaids` | 11 008 | 0,6 | 4,9 | 0,8 | 7 сут |
| `ourairports-runways` | 18 822 | 1,4 | 9,0 | 1,5 | 7 сут |
| `rgi-glaciers-central-asia` | 46 725 | 92,0 | 131,6 | 19,0 | 90 сут |
| `sensor-community-air` | 9 099 | 1,9 | 3,5 | 1,9 | 30 мин |
| `soilgrids-carbon` | 405 тайлов | 3,6 | 3,9 | 87,7 | 90 сут |
| `tectonic-plate-boundaries` | 5 824 | 2,6 | 11,0 | 2,8 | 90 сут |
| `unesco-biosphere-reserves` | 797 | <0,1 | 0,4 | 1,1 | 30 сут |
| `unesco-world-heritage` | 1 271 | 0,1 | 0,9 | 1,2 | 30 сут |
| `usgs-earthquakes` | 2 498 | 0,3 | 1,5 | 1,5 | 15 мин |
| `wri-power-plants` | 34 936 | 1,9 | 18,1 | 2,2 | 90 сут |

Всего 43 источника: 735 222 объекта и тайла, передано 325 МБ, на диске 567 МБ. Без пяти выключенных — 92 МБ и 268 МБ.
Если обновлять всё по расписанию и без ответов 304, выходит до 314 МБ в сутки, из них `sensor-community-air` — 91, `firms-viirs-world` — 61.
Память процесса — не больше 207 МБ на включённых источниках и 328 МБ на выключенных. Летом пожаров в несколько раз больше, чем зимой: `firms-viirs-world` вырастет.

## Нужен ключ

### OpenAQ
API v3, схема — `api.openaq.org/openapi.json`; без ключа — 401. 60 запросов в минуту, 2000 в час. У `/v3/parameters/2/latest` нет отбора по стране, поэтому
читаются все станции мира за сутки (до 50 страниц раз в час) и остаётся рамка. Есть ли станции Казахстана, без ключа не узнать.
Условия: <https://docs.openaq.org/about/terms> — «made available for redistribution and use throughout the world», но «users must therefore review and comply with any terms published by
data providers». Лицензия у каждого поставщика своя, в этом запросе её нет, поэтому распространение и коммерция — `false`. Нельзя строить сервис, который повторяет OpenAQ.

### data.egov.kz
API v4: <https://data.egov.kz/pages/samples>; без ключа — `403 API key is required`; ключ — параметр `apiKey`. Подключён набор
[`ps_centers`](https://data.egov.kz/datasets/view?index=ps_centers) (ЦОНы страны, обновлён 12.12.2026) с полем `geoposition`; поля взяты из открытого
описания `/meta/ps_centers/data`, сам ответ не проверен.
Остальные найденные наборы с координатами — областные (больницы, школы, музеи Туркестанской области), с разными полями и меняющимися версиями;
их администратор добавляет сам. Осторожно: в них бывают ФИО и телефоны руководителей.
Условия: правила портала, приказ № 143-НҚ от 07.04.2025, <https://adilet.zan.kz/rus/docs/V2500035957> (прочитаны на `zakon.uchet.kz`): открытые данные — «предназначенные для свободного
использования, обработки, повторной публикации и распространения». Коммерческое использование не названо, поэтому `commercial = false`.
По выдаче поиска, правила изложены в новой редакции приказом № 251-НҚ от 29.05.2026; какую редакцию показывает `zakon.uchet.kz`, не сверено.

## Нужны договор или разрешение

- **Казгидромет** (kazhydromet.kz). Есть интерактивные карты и базы, документированного API не найдено; внизу сайта «Все права защищены», услуги — по
  [прейскуранту](https://www.kazhydromet.kz/ru/uslugi/preyskurant) государственной монополии (приказ № 274-п от 14.11.2024). Внутренние адреса карт не использовались.
- **map.gov.kz**, геопортал НИПД. GeoNode, открытый каталог на 3803 набора (дороги, гидрография, населённые пункты по областям). Просмотрено 100 последних: у всех лицензия
  `not_specified` и выдано только право просмотра. Самый ценный кандидат после разрешения.
- **ru.qaj.kz**. Сервер отдаёт неполную цепочку сертификатов TLS; проверку мы не отключали, поэтому содержимое не видели.
- **kaztoll.kz**. Сайт обещает прямые трансляции с пунктов оплаты; условий показа у третьих лиц и API не найдено. Личный кабинет не открывали.
- **Городские и туристические камеры** (например, shymbulak.com/live). Смотреть можно, разрешения встраивать не найдено. Сайты-сборники чужих камер источником не считаются.
- **GDACS**. API `gdacs.org/gdacsapi` отвечает без ключа, но в [условиях](https://www.gdacs.org/About/termofuse.aspx) только отказ от ответственности, разрешения на хранение и распространение нет.

## Не подключаются

- **ashyq.data.gov.kz** — страница пуста без JavaScript; ни API, ни лицензии найти не удалось.
- **stat.gov.kz** — [условия](https://stat.gov.kz/ru/description/) отличные: «для любых целей … свободно, бесплатно, бессрочно и без ограничения территории использования … со ссылкой на источник».
  Но на просмотренных страницах — таблицы по регионам, без координат и без документированного API. Пригодится для раскраски областей.
- **ECMWF Open Data** — «governed by the Creative Commons CC-BY-4.0 licence», «may be redistributed and used commercially»
  ([страница](https://www.ecmwf.int/en/forecasts/datasets/open-data)). Формат GRIB2, его мы не читаем. Первый кандидат на настоящий прогноз погоды.
- **Copernicus Data Space** — каталог STAC открыт, снимки — после регистрации, для показа нужна обработка. Лицензия снимков в этот раз не читалась, поэтому флаги `false`.
- **GTFS** — в каталоге Mobility Database (`feeds_v2.csv`) ни одной записи Казахстана. Есть исследовательский набор по автобусам Астаны за июль–сентябрь 2024
  (MDPI Data 10(8):119) — не расписание и не официальный; его лицензия не проверена.
- **Минтранс, Комитет автодорог** — открыта только первая страница на gov.kz; открытых данных о дорогах отдельно от КазАвтоЖол не найдено.

### Проверены 24.12.2026 и не взяты

| Источник | Почему |
|---|---|
| WDPA (охраняемые территории мира) | своя лицензия: без коммерческого использования и передачи дальше |
| GAR15, Planet (покрытие дорог) | только некоммерческое использование |
| EUMETSAT EUMETView | из условий не понять, можно ли хранить и передавать; нужен вопрос владельцу |
| GDACS через NASA EONET | казахстанские события в нём — от GDACS, разрешения нет |
| PortWatch | условия МВФ |
| IATI | лицензия у каждого издателя своя |
| GBIF | лицензии смешаны по записям, часть некоммерческая |
| GLIMS WFS | сказано только «цитировать»; вместо него — RGI 7.0 |
| Метеориты NASA | лицензия не указана |
| NOAA ISD | ограничения резолюции 40 ВМО |
| Wikidata | сервис запросов просит контакт в User-Agent; вживую не проверялся |
| Ramsar | сайт отвечает 403 автоматическим запросам; не обходили |
| USGS MRDS, NGA World Port Index, kndc.kz | не отвечали (503) |
| JRC GHSL | «unavailable until 4 January» |
| GDO, засуха | сервис отвечает 400 на описанный запрос |
| Оползни NASA | не ответил |
| adsb.lol | 500 запросов в сутки и почти нет приёмников в Казахстане |
| Safecast | по Казахстану только замеры 2019 года |
| Healthsites, HOTOSM, COD-AB | сделаны из OSM или уже есть в карте |
| GeoNuclearData | повторяет WRI и OSM |
| GLIDE | по Казахстану 33 события без точного места |
| ROR (научные организации) | координаты города, а не здания |
| Macrostrat | цвета без легенды, непонятно, что показано |
| WorldPop, GPW | растры GeoTIFF не читаем; население уже есть у Kontur |
| DLR WSF | повторяет население и земной покров |
| GEBCO | рельеф в карте уже есть |
| NO₂ в GIBS | глобального слоя нет |
| minerals.e-qazyna.kz (недропользование) | на странице нет разрешения хранить и передавать; нужен запрос владельцу |
| ecogosfond.kz, qoldau.kz | открытой лицензии на странице нет |
| ca-climate.org | «Все права защищены» |
| cawater-info.net | лицензии на странице нет |
| opendata.kz, geoportal.gharysh.kz, water.gov.kz, hydro.gov.kz, geology.gov.kz | не открылись |

Казахстанские порталы проверены бегло: только первые страницы. Panoramax и citybikes не оценивались.

**Больше 100 МБ, нужны согласие и место:** RiverATLAS Казахстана 124,7 МБ, BasinATLAS Казахстана 272 МБ (CC BY 4.0), покрытие дорог HeiGIT 270–686 МБ (ODbL),
HydroLAKES всего мира около 800 МБ, Kontur всего мира 3 км — 188 МБ и 400 м — 2,6 ГБ, RGI всех регионов около 464 МБ.

## Уже в карте

- **OpenStreetMap** — ODbL 1.0, <https://www.openstreetmap.org/copyright>: «You are free to copy, distribute, transmit and adapt our data, as long as you credit OpenStreetMap and its contributors».
- **Overture Maps** — лицензия у каждой темы и записи своя, <https://docs.overturemaps.org/attribution/>; отбор — `geosource::registry::terms`.
- **GeoNames** — CC BY, «commercial usage is allowed», <https://www.geonames.org/export/>; лежит отдельными файлами.
