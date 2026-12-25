# Открытые источники для Jafari Maps, проверка P2

Проверено 25.12.2026 единичными запросами с User-Agent `jafari-maps/1.0`. Юридической экспертизы не было. Уже подключённое (docs/SOURCES.md) заново не проверялось.
«Да» — прямо следует из условий. «Оценка» — посчитано по нескольким замерам, а не измерено целиком. Рамка Казахстана: 46–88° в. д., 40–56° с. ш.; сама страна — примерно половина рамки.

## Сводка

| № | Источник | Лицензия | Хр. / расп. / комм. | Ключ | robots.txt | Формат | Казахстан | Мир | Обновлён | Решение |
|---|---|---|---|---|---|---|---|---|---|---|
| 1а | Blue Marble (август 2004) через GIBS | материалы NASA | да / да / да, без намёка на одобрение NASA | нет | нет файла (404) | JPEG, WMTS, z0–8 | ~10 МБ (z6–8) | ~23 МБ (z0–5); ~1,3 ГБ (z0–8), оценка | 2004 | **брать** |
| 1б | Blue Marble, 12 месяцев, файлы | то же | то же | нет | `assets.science.nasa.gov`: `Disallow: /`; `eoimages` не ответил | GeoTIFF, JPEG, PNG | — | размеры не проверены | 2004 | программе не брать; файл может принести человек |
| 1в | Black Marble 2012 и 2016 через GIBS | то же | то же | нет | нет файла | PNG, WMTS, z0–8 | ~46 МБ | ~80 МБ (z0–5), оценка сверху | 2016 | **брать** |
| 1г | Black Marble VNP46A4, годовой | страница 403 | не проверено | вход Earthdata | вместо файла страница входа | не проверен | не проверено | не проверено | не проверено | не брать |
| 1д | EOG VNL, годовые огни | CC BY 4.0 для «многих» продуктов | да / да / да, по продукту | не проверено | `/nighttime_light` закрыт | не проверен | не проверено | не проверено | не проверено | не брать |
| 2а | ESA WorldCover, композит Sentinel-2, 2020 и 2021 | CC BY 4.0 | да / да / да | нет | нет файла | COG, 4 канала, 10 м | рамка: 388 ГБ (2021), 309 ГБ (2020); обзор 40 м ~27 ГБ, 80 м ~8 ГБ | не измерен | 2022, больше не обновляется | **брать обзорный уровень**, согласие на объём |
| 2б | GIBS HLS, 30 м, по датам | открытые данные NASA | да / да / да | нет | нет файла | PNG, z0–12 | город на дату ~2–3 МБ | не нужен | ежедневно, с 2013 | **брать для городов** |
| 2в | GIBS Landsat WELD, годовые | открытые данные NASA | да / да / да | нет | нет файла | JPEG, z0–12 | город на год ~0,3 МБ | не нужен | 1984–2000, с пропуском | **брать для городов** |
| 2г | Sentinel-2 cloudless 2016 (EOX) | CC BY 4.0 | да / да / да | нет | нет файла (400 и картинка) | JPEG, z0–14 | z12 рамки ~3 ГБ, 132 тыс. тайлов | 856 ГБ (по цифре для 2025) | 2017 | решает владелец |
| 2д | Sentinel-2 cloudless 2018–2025 | CC BY-NC-SA 4.0 или платная | да / **нет** / **нет** без покупки | нет | то же | то же | страна от €1 500 | €6 000, 856–1018 ГБ | 2025 | не брать |
| 2е | Sentinel-2 L2A COG, AWS (Element 84) | уведомление Copernicus | да / да / цель не ограничена | нет | нет файла | COG, 10 м | ~0,3 ГБ на сцену | не нужен | ежедневно, с 2015 | решает владелец |
| 2ж | Copernicus Data Space | снимки — как 2е; прочее на портале только некоммерческое | как 2е / **нет** для прочего | учётная запись | разрешено | SAFE, COG | — | — | ежедневно | не брать, есть 2е |
| 2з | Landsat, AWS `usgs-landsat` | без ограничений | да / да / да | учётная запись AWS, трафик платный | не проверялся | COG, 30 м | не измерен | — | ежедневно | не брать, есть 2б |
| 2и | Sentinel-2 L2A 120 м (Sinergise) | CC BY 4.0 | да / да / да | нет | нет файла | GeoTIFF | 2,7 ГБ за декаду (RGB, зоны 39–45) | не измерен | найдены 2019 и 2020 | не брать |
| 3 | WorldPop R2025A, 2015–2030 | CC BY 4.0 | да / да / да | нет | нет файла | GeoTIFF | 48 МБ (100 м), 2,2 МБ (1 км) | 276 МБ (1 км) | 08.2025 | по желанию |
| 4а | Microsoft Building Footprints | CDLA-Permissive-2.0 | да / да / да | нет | нет файла | GeoJSONL .csv.gz | 553 МБ, 877 файлов; **высот в выборке нет** | ~117 ГБ | 12.11.2026 | не брать отдельно |
| 4б | Google Open Buildings 2.5D | CC BY 4.0 или ODbL | да / да / да | не проверено | не проверялся | растр 4 м | **нет** | 58 млн км² | 2023 | не брать |
| 4в | GHSL GHS-BUILT-H | повторное использование с указанием источника | да / да / не сказано | не проверено | сервер JRC закрыт | растр 100 м | не измерен | не измерен | набор P2023A | отложить |
| 4г | GlobalBuildingAtlas | высоты и LoD1 — CC BY-NC 4.0 | да / да / **нет** | нет | — | — | — | контуры ODbL 462 ГБ | — | не брать |
| 4д | 3D-GloBFP | CC BY 4.0 на Zenodo; у файлов на Figshare лицензия пустая | заявлено да / да / да | нет | Figshare API: нет файла | Shapefile, высота у каждого здания | 1,2 ГБ, 32 файла вместе с соседями | 198 ГБ | 12.2025 | **решает владелец** |
| 5а | ECMWF: точка росы, порывы, до 360 ч | CC BY 4.0 | да / да / да | нет | нет файла | GRIB2 + `.index` | — | +15,5 МБ на обновление (16 сроков) | 4 раза в сутки | **брать** |
| 5б | NOAA GFS 0,25° | открытые данные NOAA | да / да / да | нет | нет файла | GRIB2 + `.idx` | — | ~10 МБ на срок | 4 раза в сутки | запасной источник |
| 5в | NOAA GMGSI, облачность со спутников | открытые данные NOAA | да / да / да | нет | нет файла | NetCDF4, ~8 км | — | 7,3 МБ в час | ежечасно | **брать** |
| 5г | GOES, Himawari | открытые данные NOAA и NASA | да / да / да | нет | нет файла | PNG в GIBS | GOES не видит; Himawari — только юго-восток | — | каждые 10 мин | не брать |
| 6в | USNO Bright Star Catalog v1 (Zacharias и др., 2022) | CC BY 4.0, см. 6 | да / да / да, но см. ниже | нет | зеркало VizieR в Гарварде: нет файла | TSV | — | 96 КБ, 1423 звезды | 2022 | **взят**; владелец подтверждает перед выпуском |
| 6а | HYG 4.x | CC BY-SA 4.0 | да / да / да, но см. ниже | нет | GitHub: нет файла; Codeberg `/raw/` закрыт | CSV | — | 13,6 МБ .gz; до 6-й величины ~0,3 МБ (оценка) | 07.2026 | **решает владелец** |
| 6б | Yale BSC5 | не определена | не сказано | нет | `tdc-www.harvard.edu`: `Disallow: /` | текст | — | 0,6 МБ | 1991 | не брать |
| 6в | Hipparcos, Gaia (ESA) | CC BY-NC 3.0 IGO | да / да / **нет** | нет | разрешено | — | — | — | — | не брать |
| 7 | data.egov.kz | правила портала | да / да / не сказано | **нужен** (без ключа 403) | API не закрыт | JSON | по набору | — | правила от 29.05.2026 | как сейчас |
| 8а | OpenFlights, маршруты | ODbL + DbCL | да / да / на условиях ODbL | нет | GitHub: нет файла | CSV | 310 записей, 119 пар аэропортов | 2,4 МБ | **06.2014** | **решает владелец** |
| 8б | Natural Earth: ж/д, порты | общественное достояние | да / да / да | нет | 403 | Shapefile | портов Каспия нет | 15,1 МБ и 52 КБ | 2021 | не брать, в OSM подробнее |
| 8в | Global Shipping Lanes | противоречива | не определить | нет | GitHub: нет файла | GeoJSON | нет | 1,2 МБ | 2022 | не брать |
| 8г | Всемирный банк, плотность судов | CC BY 4.0 | да / да / да | нет | разрешено | растр ~500 м, zip | покрытие Каспия не проверено | 510 МБ | 2015–02.2021 | по желанию |
| 8д | GTFS Казахстана | — | — | — | — | — | **нет** | — | — | не найден |

## Рекомендуемый набор

Объёмы — оценка по замеренным тайлам, если не сказано иное.

**Минимум, около 0,7 ГБ разово:**

| Что | Объём |
|---|---|
| Blue Marble с рельефом дна, мир z0–5 + Казахстан z6–8 | ~35 МБ |
| Black Marble 2016, те же масштабы | ~130 МБ |
| HLS, 20 городов, 6 дат, z8–12 | ~0,4 ГБ |
| Landsat WELD, 20 городов, 2 года | ~15 МБ |
| WorldPop Казахстан, 100 м (по желанию) | 48 МБ, измерено |

**Регулярно:**
- ECMWF с влажностью и порывами, 6–96 ч — 70 МБ на обновление вместо 54;
- GMGSI, один инфракрасный канал раз в 3 часа — 59 МБ в сутки.

**С отдельным согласием на объём:** Sentinel-2 из WorldCover 2021, обзорный уровень 40 м — ~27 ГБ на рамку, ~14 ГБ на страну; уровень 80 м — ~8 и ~4 ГБ.
Доля уровней измерена на одном файле (Алматы: 592,5 МБ всего, 41,7 МБ на 40 м, 11,7 МБ на 80 м) и перенесена на остальные. Готовые тайлы z0–12 займут ~3,5 ГБ на рамку.

## Нужно решение владельца

1. **Звёзды.** Взят каталог USNO под CC BY 4.0. Одно сомнение остаётся: блеск и цвет в нём перенесены из Hipparcos, а его ESA раздаёт как CC BY-NC. Если это не
   устраивает, удаляют `packages/maps-sdk/src/stars.ts` и переключатель «Звёзды»: небо работает и без них. HYG не взят: он объявлен CC BY-SA 4.0, но собран из Hipparcos (у ESA — некоммерческая) и Yale (права не определены).
2. **Высоты зданий.** Единственный найденный набор с высотами по Казахстану и заявленной коммерческой лицензией — 3D-GloBFP. Высоты там расчётные, контуры взяты в том числе из OSM (ODbL),
   а у файлов на Figshare поле лицензии пустое. Стоит написать авторам.
3. **Авиамаршруты.** OpenFlights — это 2014 год. Показывать можно только как исторические данные.
4. **Объём снимков** Sentinel-2.

## Подробности

### 1. Дневная и ночная Земля
- **Blue Marble.** <https://science.nasa.gov/earth/earth-observatory/blue-marble-next-generation/>: «Anyone using or republishing Blue Marble: Next Generation please credit “NASA Earth Observatory.”»
- **Общие правила NASA.** <https://www.nasa.gov/nasa-brand-center/images-and-media/>: «generally are not subject to copyright in the United States»; о коммерции — «it must not explicitly or implicitly convey NASA’s endorsement of commercial goods or services».
- **Месяц.** В GIBS только август 2004 (метаданные слоя: «Blue Marble (August 2004)»). Других месяцев там нет, смену сезонов на них не построить.
- **Адреса.** `gibs.earthdata.nasa.gov/wmts/epsg3857/best/{слой}/default/GoogleMapsCompatible_Level8/{z}/{y}/{x}.jpeg`, слои `BlueMarble_NextGeneration`, `BlueMarble_ShadedRelief`, `BlueMarble_ShadedRelief_Bathymetry`.
  Ночь: `VIIRS_Black_Marble/default/2016-01-01/GoogleMapsCompatible_Level8/{z}/{y}/{x}.png`, годы 2012 и 2016.
- **Замер, 8 тайлов каждого слоя.** Blue Marble 2–19 КБ, Black Marble 24–86 КБ.
- **Файлы Black Marble 2016.** <https://science.nasa.gov/earth/earth-observatory/earth-at-night/maps/>: JPEG и GeoTIFF, 3600×1800, 13500×6750 и 86400×43200 (8 частей). Где они лежат, не проверялось.
- **eoimages.gsfc.nasa.gov** не ответил (тайм-аут, http и https).
- **VNP46A4.** Страница продукта — 403, `ladsweb` вместо robots.txt отдаёт вход Earthdata.
- **EOG.** <https://eogdata.mines.edu/products/vnl/>: «Many of the VIIRS Nighttime Lights data are available under Creative Commons Attribution 4.0 International license». Документ с перечнем продуктов — PDF, прочитать не удалось.

### 2. Снимки
- **WorldCover S2.** <https://registry.opendata.aws/esa-worldcover-vito-composites/>: «License CC-BY 4.0». <https://esa-worldcover.org/en/data-access>: «provided free of charge, without restriction of use».
  `esa-worldcover-s2.s3.eu-central-1.amazonaws.com/rgbnir/{год}/N{ш}/ESA_WorldCover_10m_{год}_{v100|v200}_N{ш}E{д}_S2RGBNIR.tif`. Медиана за год. Рамка: 671 файл (2021), 670 (2020). Внутри обзорные уровни 20, 40, 80 и 160 м, их можно читать через Range.
- **EOX.** <https://cloudless.eox.at/documentation/faq>: «the 2016 vintage is published under the CC BY 4.0 license»; просят «spread out your requests rather than sending large batches all at once».
  <https://cloudless.eox.at/license-non-commercial>: 2018–2025 — CC BY-NC-SA 4.0. Платная лицензия, <https://cloudless.eox.at/license-deed>: «you may not directly redistribute the licensed material to third parties».
  В WMTS есть слой 2017 с пометкой CC BY 4.0, но на странице лицензий его нет, а три проверенных тайла пустые.
- **HLS в GIBS.** Слои `HLS_S30_…` (с 28.11.2015) и `HLS_L30_Nadir_BRDF_Adjusted_Reflectance` (с 22.03.2013), PNG. Один тайл z12 над Алматы проверен через день, 1–23 августа:

  | Год | Дни с данными, L30 | Дни с данными, S30 |
  |---|---|---|
  | 2014 | 9 | — |
  | 2016 | 5, 21 | 9 |
  | 2018 | 11 | 9, 19 |
  | 2020 | 9 (частично) | 3, 13, 23 |
  | 2022 | 7, 15, 23 | 3, 13, 15 (частично) |
  | 2024 | 3, 11, 19 | 7, 17 |

  Пустой тайл весит 334 байта. Дни надо подбирать для каждого города, облачность — проверять глазами. Тайл 27.08.2026 просмотрен: город читается.
- **WELD в GIBS.** Годовые мозаики `Landsat_WELD_CorrectedReflectance_TrueColor_Global_Annual`, периоды с 12.1983 по 12.1985, с 12.1988 по 12.1990, с 12.1998 по 12.2000. Тайл 1998 года над Алматы просмотрен, хороший; за 1984 год почти пустой (1,7 КБ). Между 2000 и 2013 годами снимков 30 м в GIBS не нашлось.
- **MODIS и VIIRS в GIBS.** Terra с 24.02.2000, Aqua с 03.07.2002, NOAA-20 с 05.01.2018; z0–9. Условия те же, что у подключённых слоёв GIBS.
- **Уведомление Copernicus.** <https://sentinels.copernicus.eu/documents/247904/690755/Sentinel_Data_Legal_Notice>: разрешены «reproduction; distribution; communication to the public; adaptation, modification and combination with other data».
  Слова «commercial» нет, но цель не ограничена. Подпись — «Contains modified Copernicus Sentinel data [Year]». Это закрывает пробел у `copernicus-sentinel` в SOURCES.md.
- **Element 84.** STAC `earth-search.aws.element84.com/v1`, коллекция `sentinel-2-c1-l2a`, с 27.06.2015, без ключа. Файл `TCI.tif` у трёх сцен — 287–321 МБ. На странице реестра старой коллекции `sentinel-2-l2a-cogs` сказано, что догрузка истории приостановлена.
- **Data Space.** <https://dataspace.copernicus.eu/terms-and-conditions>: «Any other contents … are intended for non-commercial use»; «do not grant the right to resell or redistribute». К самим снимкам Sentinel это не относится. Для квартальных мозаик нужен клиент OAuth.
- **Landsat.** <https://registry.opendata.aws/usgs-landsat/>: «There are no restrictions on Landsat data downloaded from the USGS; it can be used or redistributed as desired». Бакет — Requester Pays. Страница USGS содержимого не отдала (202).

### 3. WorldPop
<https://www.worldpop.org/faq/>: «Users are free to use, copy, distribute, transmit, and adapt the work for commercial and non-commercial purposes, without restriction, as long as clear attribution of the source is provided».
`data.worldpop.org/GIS/Population/Global_2015_2030/R2025A/2026/KAZ/v1/100m/constrained/kaz_pop_2026_CN_100m_R2025A_v1.tif`.
Против Kontur: сетка мельче (100 м против 400 м) и есть ряд 2015–2030, то есть видно изменение. Но это тоже модель, и нужно чтение GeoTIFF. Если динамика не нужна, хватает Kontur.

### 4. Высоты зданий
- **Microsoft.** <https://github.com/microsoft/GlobalMLBuildingFootprints>: «freely available for download and use under CDLA Permissive 2.0». Проверены четыре файла Казахстана (выпуск 02.2026), 7 882 здания: высота у всех −1. Остальные 874 не проверялись.
  Здания Microsoft уже есть в Overture, поэтому отдельно они ничего не добавляют.
- **Google 2.5D.** Казахстана в списке стран на <https://sites.research.google/gr/open-buildings/temporal/> поиск не нашёл.
- **GHSL.** Сайт JRC закрыт «until 3 January (inclusive)». Условия взяты из каталога Earth Engine: «open and free data. Reuse is authorised, provided the source is acknowledged». Это средняя высота на 100 м, а не высота здания.
- **GlobalBuildingAtlas.** <https://github.com/zhu-xlab/GlobalBuildingAtlas>: «CC BY-NC 4.0 height maps (GBA.Height)».
- **3D-GloBFP.** <https://zenodo.org/records/15487037>: CC BY 4.0, 2020 год, ошибка 1,9–14,6 м по 33 районам мира; контуры — Microsoft, OSM, Google, EUBUCCO.

### 5. Погода
- **ECMWF.** В том же наборе и под той же лицензией есть `2d` (точка росы), `10fg` или `10fg3` (порывы), `lcc`, `mcc`, `hcc` (облачность по ярусам), `r` (влажность на уровнях давления). Готовой влажности на 2 м нет, она считается из `2t` и `2d`.
  Имя порывов меняется со сроком: `10fg` на 6, 24, 48, 150, 240 и 360 ч, `10fg3` на 96, 99, 120 и 144 ч. На сроке 0 поле пустое.
  Шаги по [странице ECMWF](https://www.ecmwf.int/en/forecasts/datasets/open-data): выпуски 00 и 12 — «0 to 144 by 3, 150 to 360 by 6», 06 и 18 — «0 to 144 by 3».

  | Горизонт, шаг 6 ч | Сейчас + влажность + порывы | И ещё три яруса облаков |
  |---|---|---|
  | 96 ч | 70 МБ | 90 МБ |
  | 144 ч | 105 МБ | 135 МБ |
  | 240 ч | 175 МБ | 226 МБ |
  | 360 ч | 262 МБ | 338 МБ |

- **GFS.** <https://registry.opendata.aws/noaa-gfs-bdp-pds/>: «open to the public and can be used as desired»; нельзя намекать на одобрение NOAA. Range работает (206), файл срока — 536 МБ, проверен срок до 384 ч.
  17 нужных полей вместе со средними за период — 16,7 МБ на срок, без средних и дублей ~10 МБ. Есть готовая влажность 2 м, видимость и толщина снега.
- **GMGSI.** <https://registry.opendata.aws/noaa-gmgsi/>, условия те же. Мозаика геостационарных спутников, «approximate 8 km», «updated every hour». Файл инфракрасного канала за 12 ч 24.12.2026 — 7,3 МБ. Нужно чтение NetCDF4 (HDF5). Содержимое не открывалось, качество над Казахстаном не проверено.
- **Himawari.** Тайл z6 над Алматы есть, западнее (x=42) пусто.

### 6. Звёзды
- **USNO Bright Star Catalog (UBSC) v1.** N. Zacharias и др. 2022, AJ 164, 36, <https://doi.org/10.3847/1538-3881/ac686d>. На странице статьи: «Original content from this work may be
  used under the terms of the Creative Commons Attribution 4.0 licence»; то же в метаданных Crossref. Каталог — машиночитаемая таблица этой статьи, получен из VizieR `J/AJ/164/36`
  (зеркало vizier.cfa.harvard.edu), SHA-256 выгрузки `0db967c64a4d74dfd116df6c01d9254413c5509ea484c246fa65cf95b52ab238`. Почти полон до величины 3, до 4,5 — 729 звёзд, до 6 — 1338.
  Положения авторы вычислили сами (в том числе по промежуточным данным Hipparcos), блеск Hp и цвет B−V взяты из Hipparcos. Изменено нами: места приведены к 2025 году, числа округлены и
  упакованы (`packages/maps-sdk/scripts/stars.mjs`). Указание автора — в NOTICE, `packages/maps-sdk/NOTICE.md` и в «О карте».
- **HYG.** <https://codeberg.org/astronexus/hyg>: «licensed under a Creative Commons Attribution-ShareAlike 4.0 International License»; 119 614 звёзд. На GitHub лежит архивная версия 4.0 (13,6 МБ .gz).
- **Hipparcos.** <https://www.cosmos.esa.int/web/hipparcos/catalogues>: «distributed under the CC BY-NC 3.0 IGO licence». Gaia — то же, <https://www.cosmos.esa.int/web/gaia-users/license>.
- **Yale.** <https://heasarc.gsfc.nasa.gov/W3Browse/star-catalog/bsc5p.html>: «does not own the copyright and, therefore, does not control the licensing for commercial usage». При этом data.gov помечает ту же таблицу как работу правительства США.
- **d3-celestial.** Код под BSD, `stars.6.json` 0,66 МБ. Звёзды обозначены номерами Hipparcos, происхождение данных в описании не раскрыто: вопрос тот же.
- **NASA Deep Star Maps 2020.** <https://science.nasa.gov/svs/deep-star-maps-2020/>: готовая картинка неба от 4096×2048 (EXR), по Hipparcos, Tycho-2 и Gaia. Файлы на `assets.science.nasa.gov`, закрытом для программ; скачать может человек.
- **CDS VizieR.** Файлы каталогов и страница лицензий — 404.

### 7. data.egov.kz
Без ключа: `{"error":"API key is required","status":"403"}`. Правила прочитаны на <https://zakon.uchet.kz/rus/docs/V2500035957>: действует редакция приказа № 251-НҚ от 29.05.2026, в силе с 12.07.2026. Это закрывает вопрос о редакции в SOURCES.md.
Открытые данные — «предназначенные для свободного использования, обработки, повторной публикации и распространения». Поиск по слову «коммерч» в тексте ничего не дал. `adilet.zan.kz` не ответил.
Транспортные наборы, попавшиеся в поиске, созданы в 2016–2017 годах (авиа- и ж/д маршруты Акмолинской области, автобусы Туркестанской). Содержимое без ключа не проверить.

### 8. Потоки
- **OpenFlights.** <https://openflights.org/data.php>: «ceased providing updates in June 2014. The current data is of historical value only»; Open Database License. Там же предлагают отдельную платную коммерческую лицензию. Хранить отдельным файлом.
- **Natural Earth.** <https://www.naturalearthdata.com/about/terms-of-use/>: «All versions … are in the public domain». В слое портов 1081 запись, в рамке 46–56° в. д., 36–48° с. ш. — ни одной.
- **Shipping Lanes.** README: CC BY-SA 4.0; LICENSE: CC BY 4.0 с исключением для Statista; Zenodo: CC BY-NC 4.0.
- **Всемирный банк.** <https://datacatalog.worldbank.org/search/dataset/0037580/Global-Shipping-Traffic-Density>: «licensed under Creative Commons Attribution 4.0». Плотность, а не маршруты.
- **GTFS.** В Mobility Database (7 825 записей) Казахстана нет, в списке OSM Wiki тоже. По автобусам Астаны (три маршрута, 07–09.2024) статья под CC BY 4.0; сам набор и его лицензия не найдены.
- **Что остаётся.** Железные дороги, порты и паромы — из OSM, уже в карте. Живых открытых потоков по Казахстану не найдено: анимацию честно строить на GPS и данных самой организации.

### Не открылись
eoimages.gsfc.nasa.gov, adilet.zan.kz, mediatum.ub.tum.de (не ответили); earthdata.nasa.gov, opensky-network.org, unece.org (403); msi.nga.mil, lpdaac.usgs.gov (503); CDS VizieR (404); JRC GHSL (закрыт до 3 января); usgs.gov (202, пусто).

### Нарушения robots.txt при проверке
Часть запросов ушла раньше, чем был прочитан robots.txt. После этого к закрытым путям обращений не было, кроме второго запроса к Zenodo, отмеченного ниже.
- `tdc-www.harvard.edu` (`Disallow: /`): страница каталога, readme и два HEAD.
- `codeberg.org`: файл LICENSE через `/raw/` и один запрос `/api/`.
- `zenodo.org`: два поисковых запроса к `/api`. Второй — в одной команде с чтением robots.txt.
